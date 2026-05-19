use clap::Parser;
use parking_lot::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::path::PathBuf;

mod synth;
mod config;
mod cli;
mod sound_engine;
mod keyboard_monitor;
mod event_dispatcher;

pub use synth::{SynthParams, Waveform, AudioSample, MidiSynthesizer, drum_params, note_params, chime_params};
pub use config::{Config, Mode, ConfigLoader};
pub use cli::Cli;
pub use sound_engine::SoundEngine;
pub use keyboard_monitor::{KeyEvent, Monitor};
pub use event_dispatcher::{EventDispatcher, SoundFilter};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<RwLock<Config>>,
    pub synth: Arc<RwLock<MidiSynthesizer>>,
    pub sound_engine: Arc<RwLock<SoundEngine>>,
    pub dispatcher: Arc<RwLock<EventDispatcher>>,
    pub socket_shutdown: Arc<AtomicBool>,
}

impl AppState {
    pub fn new(config: Config, sound_filter: Option<SoundFilter>) -> Result<Self, Box<dyn std::error::Error>> {
        let synth = Arc::new(RwLock::new(MidiSynthesizer::new()));
        let sound_engine = SoundEngine::new()?;
        let se_owned = Arc::new(RwLock::new(sound_engine));
        let dispatcher = Arc::new(RwLock::new(EventDispatcher::new(
            Arc::new(RwLock::new(config.clone())),
            se_owned.clone(),
            sound_filter,
        )));

        Ok(Self {
            config: Arc::new(RwLock::new(config)),
            synth,
            sound_engine: se_owned,
            dispatcher,
            socket_shutdown: Arc::new(AtomicBool::new(false)),
        })
    }
}

#[derive(Parser, Debug)]
#[command(name = "musical_keyboard")]
#[command(about = "Keyboard sound generator — each key plays a different note")]
struct Args {
    #[arg(long, help = "Run as daemon in background")]
    daemon: bool,
    #[arg(long, default_value = "512", help = "Audio buffer size in frames")]
    buffer_size: u32,
    #[arg(long, help = "Path to sample bank directory")]
    sample_bank_path: Option<PathBuf>,
    #[arg(long, help = "Path to config file")]
    config: Option<PathBuf>,
    #[arg(long, conflicts_with = "melodic_only", help = "Only play drum sounds")]
    drums_only: bool,
    #[arg(long, conflicts_with = "drums_only", help = "Only play melodic sounds (notes and chimes)")]
    melodic_only: bool,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::init();
    let args = Args::parse();

    let config_path = args.config
        .or_else(|| {
            std::path::Path::new("config.toml").exists().then(|| std::path::PathBuf::from("config.toml"))
        })
        .or_else(|| dirs::config_dir().map(|p| p.join("musical_keyboard").join("config.toml")));

    let mut config = if let Some(ref path) = config_path {
        ConfigLoader::new(path).load().unwrap_or_else(|e| {
            log::warn!("config load failed (using default): {}", e);
            Config::default()
        })
    } else {
        Config::default()
    };

    config.buffer_size = args.buffer_size;
    if let Some(path) = args.sample_bank_path {
        config.sample_bank_path = path;
    }

    let sound_filter = if args.drums_only {
        Some(SoundFilter::DrumsOnly)
    } else if args.melodic_only {
        Some(SoundFilter::MelodicOnly)
    } else {
        None
    };

    let app_state = AppState::new(config, sound_filter)?;

    if args.daemon {
        log::info!("starting musical_keyboard daemon...");
        run_daemon(app_state);
    } else {
        run_foreground(app_state)?;
    }

    Ok(())
}

fn run_foreground(state: AppState) -> Result<(), Box<dyn std::error::Error>> {
    let mut mask: libc::sigset_t = unsafe { std::mem::zeroed() };
    unsafe {
        libc::sigemptyset(&mut mask);
        libc::sigaddset(&mut mask, libc::SIGINT);
        libc::pthread_sigmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut());
    }

    state.sound_engine.write().start()?;

    eprintln!("[audio] playing startup beep to verify audio pipeline...");
    let beep = crate::synth::AudioSample::render(
        &crate::synth::SynthParams {
            waveform: crate::synth::Waveform::Sine,
            frequency: 880.0,
            duration_ms: 300,
            attack: 0.005,
            decay: 0.05,
            sustain: 0.8,
            release: 0.2,
            velocity: 0.7,
        },
        44100,
    );
    state.sound_engine.read().play(&beep);
    std::thread::sleep(std::time::Duration::from_millis(400));
    eprintln!("[audio] startup beep done");

    let dispatcher = state.dispatcher.clone();
    let mut monitor = Monitor::new();
    monitor.subscribe(move |event: keyboard_monitor::KeyEvent| {
        dispatcher.read().on_key_event(event_dispatcher::KeyEvent {
            keycode: event.keycode,
            pressed: event.pressed,
        });
    });
    monitor.start()?;

    let socket_shutdown = state.socket_shutdown.clone();
    let cli = Cli::new(state.config.clone(), state.sound_engine.clone(), state.socket_shutdown.clone());
    std::thread::spawn(move || {
        if let Err(e) = listen_socket(cli, socket_shutdown) {
            log::error!("cli error: {}", e);
        }
    });

    let sigint_shutdown = state.socket_shutdown.clone();
    std::thread::spawn(move || {
        let mut sig: libc::c_int = 0;
        loop {
            let res = unsafe { libc::sigwait(&mask, &mut sig) };
            if res == libc::SIGINT {
                eprintln!("[main] Ctrl+C received, shutting down...");
                sigint_shutdown.store(true, Ordering::SeqCst);
                unsafe {
                    libc::pthread_kill(libc::pthread_self() as libc::pthread_t, libc::SIGINT);
                }
                break;
            }
        }
    });

    eprintln!("[main] musical_keyboard running. Press Ctrl+C to stop.");

    while !state.socket_shutdown.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    eprintln!("[main] stopping monitor and sound engine...");
    monitor.stop();
    drop(monitor);
    state.sound_engine.write().stop();
    eprintln!("[main] goodbye!");
    Ok(())
}

fn listen_socket(cli: Cli, shutdown: Arc<AtomicBool>) -> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::net::UnixListener;
    use std::io::{Read, Write};
    use std::time::Duration;

    let socket_path = cli.socket_path().to_path_buf();
    if socket_path.exists() {
        std::fs::remove_file(&socket_path)?;
    }

    let listener = UnixListener::bind(&socket_path)?;
    listener.set_nonblocking(true)?;
    log::info!("listening on {}", socket_path.display());

    let mut buf = [0u8; 1024];
    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                if let Ok(n) = stream.read(&mut buf) {
                    let cmd = String::from_utf8_lossy(&buf[..n]);
                    let resp = cli.handle_command(&cmd);
                    let _ = stream.write_all(resp.as_bytes());
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                log::error!("accept error: {}", e);
            }
        }
    }
    log::info!("socket listener stopped");
    Ok(())
}

///
///The problem: when fork() is called, it duplicates all threads of the parent process.
///The child then has multiple threads running at the moment of fork, but only the
///thread that called fork() continues executing in the child. Other threads that were
///blocked on locks (e.g., RwLock in AppState, or internal cpal/thread state) may
///hold those locks at the time of fork, leading to deadlocks when they try to acquire
///them again — or corrupted state if they were in the middle of an operation.
///
///Additionally, after run_foreground() returns in the child, the code immediately calls
///std::process::exit(0), which bypasses Drop on SoundEngine (which would send Command::Stop
///to the audio thread) and does not allow graceful shutdown of the keyboard monitor.
///
///Assumptions:
///- The park() at the end of run_foreground() keeps the main thread alive while the
///  audio thread and socket listener thread work.
///- In the forked child, only the first thread (the one that called fork()) continues.
///  The audio thread and socket listener thread exist in the child's address space but
///  only the main thread executes further — so park() is called in the child without
///  the other threads actively running.
///- The immediate exit(0) in the child is acceptable for daemonization since the child's
///  purpose is just to detach from the terminal; the parent prints the pid and returns.
fn run_daemon(state: AppState) {
    unsafe {
        let pid = libc::fork();
        if pid < 0 { return; }
        if pid > 0 { println!("daemon pid: {}", pid); return; }

        if libc::setsid() < 0 { return; }
        libc::signal(libc::SIGTERM, libc::SIG_DFL);
        libc::signal(libc::SIGINT, libc::SIG_DFL);

        // SAFETY: fork() has already been called; we are now in the child process.
        // run_foreground() spawns threads (audio thread, socket listener) that may hold
        // locks or be in the middle of operations. The child only executes the thread
        // that called fork(), so those other threads exist but do not execute further.
        // See documentation above for full risk analysis.
        if let Err(e) = run_foreground(state) {
            eprintln!("daemon error: {}", e);
        }
        libc::exit(0);
    }
}