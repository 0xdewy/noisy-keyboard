use std::fs::read_dir;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct KeyEvent {
    pub keycode: u32,
    pub timestamp: u64,
    pub pressed: bool,
}

impl KeyEvent {
    pub fn new(keycode: u32, pressed: bool) -> Self {
        Self {
            keycode,
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            pressed,
        }
    }
}

pub type KeyCallback = Arc<dyn Fn(KeyEvent) + Send + Sync>;

pub struct Monitor {
    callbacks: Vec<KeyCallback>,
    running: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    thread_handle: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

fn find_keyboard_event_path() -> Option<PathBuf> {
    let dev_input = PathBuf::from("/dev/input");
    if !dev_input.exists() {
        eprintln!("[keyboard] /dev/input does not exist, no raw keyboard access");
        return None;
    }

    if let Ok(entries) = read_dir(&dev_input) {
        for entry in entries.filter_map(|e| e.ok()) {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with("event") {
                let path = entry.path();
                match evdev::Device::open(&path) {
                    Ok(dev) => {
                        if let Some(name) = dev.name() {
                            let name_lower = name.to_lowercase();
                            if name_lower.contains("keyboard") || name_lower.contains("kbd") {
                                return Some(path);
                            }
                        }
                    }
                    Err(_) => {}
                }
            }
        }
    }

    Some(PathBuf::from("/dev/input/event0"))
}

impl Monitor {
    pub fn new() -> Self {
        Self {
            callbacks: Vec::new(),
            running: Arc::new(AtomicBool::new(false)),
            stopped: Arc::new(AtomicBool::new(false)),
            thread_handle: std::sync::Mutex::new(None),
        }
    }

    pub fn subscribe<F>(&mut self, f: F) where F: Fn(KeyEvent) + Send + Sync + 'static {
        self.callbacks.push(Arc::new(f));
    }

    #[cfg(target_os = "linux")]
    pub fn start(&self) -> Result<(), Box<dyn std::error::Error>> {
        use evdev::Device;

        if self.running.load(Ordering::SeqCst) {
            return Ok(());
        }

        self.running.store(true, Ordering::SeqCst);
        self.stopped.store(false, Ordering::SeqCst);
        let stopped = self.stopped.clone();
        let running = self.running.clone();
        let callbacks = self.callbacks.clone();

        let handle = std::thread::spawn(move || {
            let device_path = find_keyboard_event_path();

            let mut device = match device_path {
                Some(ref path) => match Device::open(path) {
                    Ok(dev) => Some(dev),
                    Err(e) => {
                        eprintln!("[keyboard] could not open {}: {}", path.display(), e);
                        Device::open(&PathBuf::from("/dev/input/event0")).ok()
                    }
                },
                None => {
                    eprintln!("[keyboard] no keyboard device found");
                    None
                }
            };

            if let Some(ref mut dev) = device {
                eprintln!("[keyboard] listening for key events...");
                stopped.store(true, Ordering::SeqCst);

                loop {
                    if !running.load(Ordering::SeqCst) {
                        break;
                    }
                    match dev.fetch_events() {
                        Ok(events) => {
                            for ev in events {
                                if ev.event_type() == evdev::EventType::KEY {
                                    let pressed = ev.value() == 1;
                                    let keycode = ev.code() as u32;
                                    let evt = KeyEvent::new(keycode, pressed);
                                    eprintln!("KEY {}: keycode={} pressed={}",
                                        if pressed { "PRESS" } else { "RELEASE" }, keycode, pressed);
                                    for cb in &callbacks { cb(evt.clone()); }
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!("[keyboard] read error: {}", e);
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                    }
                }
            } else {
                eprintln!("[keyboard] could not open any input device — check permissions (add user to 'input' group) or X11 forwarding");
            }

            stopped.store(true, Ordering::SeqCst);
        });

        *self.thread_handle.lock().unwrap() = Some(handle);
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    pub fn start(&self) -> Result<(), Box<dyn std::error::Error>> {
        if self.running.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.running.store(true, Ordering::SeqCst);
        self.stopped.store(false, Ordering::SeqCst);
        eprintln!("keyboard monitor: raw input not supported on this platform");
        Ok(())
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.thread_handle.lock().unwrap().take() {
            let _ = handle.join();
        }
        self.stopped.store(true, Ordering::SeqCst);
    }
}

impl Default for Monitor {
    fn default() -> Self { Self::new() }
}

impl Drop for Monitor {
    fn drop(&mut self) { self.stop(); }
}