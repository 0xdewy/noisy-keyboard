use std::fs::read_dir;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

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
    thread_handles: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>>,
}

/// Find all evdev keyboard devices by scanning /dev/input/event*.
/// Returns every device whose name contains "keyboard" or "kbd" (case-insensitive).
/// Falls back to ["/dev/input/event0"] if nothing is found.
fn find_all_keyboard_event_paths() -> Vec<PathBuf> {
    let dev_input = PathBuf::from("/dev/input");
    let mut paths = Vec::new();

    if !dev_input.exists() {
        eprintln!("[keyboard] /dev/input does not exist");
        return vec![PathBuf::from("/dev/input/event0")];
    }

    if let Ok(entries) = read_dir(&dev_input) {
        let mut candidates: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
            .map(|e| e.path())
            .collect();

        // Sort numerically so we iterate event0, event1, … event24 in order
        candidates.sort_by(|a, b| {
            let num = |p: &PathBuf| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|s| s.strip_prefix("event"))
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0)
            };
            num(a).cmp(&num(b))
        });

        for path in candidates {
            if let Ok(dev) = evdev::Device::open(&path) {
                if let Some(name) = dev.name() {
                    let lower = name.to_lowercase();
                    if lower.contains("keyboard") || lower.contains("kbd") {
                        eprintln!("[keyboard] found: {} → {}", name, path.display());
                        paths.push(path);
                    }
                }
            }
        }
    }

    if paths.is_empty() {
        eprintln!("[keyboard] no named keyboard devices found, falling back to /dev/input/event0");
        paths.push(PathBuf::from("/dev/input/event0"));
    }

    paths
}

impl Monitor {
    pub fn new() -> Self {
        Self {
            callbacks: Vec::new(),
            running: Arc::new(AtomicBool::new(false)),
            stopped: Arc::new(AtomicBool::new(false)),
            thread_handles: std::sync::Mutex::new(Vec::new()),
        }
    }

    pub fn subscribe<F>(&mut self, f: F)
    where
        F: Fn(KeyEvent) + Send + Sync + 'static,
    {
        self.callbacks.push(Arc::new(f));
    }

    #[cfg(target_os = "linux")]
    pub fn start(&self) -> Result<(), Box<dyn std::error::Error>> {
        use evdev::Device;
        use std::os::unix::io::AsRawFd;

        if self.running.load(Ordering::SeqCst) {
            return Ok(());
        }

        self.running.store(true, Ordering::SeqCst);
        self.stopped.store(false, Ordering::SeqCst);

        let device_paths = find_all_keyboard_event_paths();
        eprintln!(
            "[keyboard] monitoring {} device(s): {}",
            device_paths.len(),
            device_paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );

        let mut handles = self.thread_handles.lock().unwrap();

        for device_path in device_paths {
            let running = self.running.clone();
            let stopped = self.stopped.clone();
            let callbacks = self.callbacks.clone();
            let path = device_path.clone();

            let handle = std::thread::spawn(move || {
                let mut device = match Device::open(&path) {
                    Ok(dev) => dev,
                    Err(e) => {
                        eprintln!("[keyboard] could not open {}: {}", path.display(), e);
                        eprintln!("[keyboard] hint: check permissions (add user to 'input' group)");
                        stopped.store(true, Ordering::SeqCst);
                        return;
                    }
                };

                // Set non-blocking so we can check the `running` flag even when no
                // events arrive (e.g. when another process has EVIOCGRAB'd this device).
                let fd = device.as_raw_fd();
                unsafe {
                    let flags = libc::fcntl(fd, libc::F_GETFL, 0);
                    libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
                }

                eprintln!("[keyboard] listening on {} …", path.display());

                loop {
                    if !running.load(Ordering::SeqCst) {
                        break;
                    }

                    match device.fetch_events() {
                        Ok(events) => {
                            for ev in events {
                                if ev.event_type() == evdev::EventType::KEY {
                                    let pressed = ev.value() == 1;
                                    let keycode = ev.code() as u32;
                                    let evt = KeyEvent::new(keycode, pressed);
                                    eprintln!(
                                        "KEY {}: keycode={} pressed={}",
                                        if pressed { "PRESS" } else { "RELEASE" },
                                        keycode,
                                        pressed
                                    );
                                    for cb in &callbacks {
                                        cb(evt.clone());
                                    }
                                }
                            }
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => {
                            // No events right now — this is normal for grabbed devices
                            // or quiet keyboards. Poll again after a short sleep.
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(e) => {
                            eprintln!("[keyboard] read error on {}: {}", path.display(), e);
                            std::thread::sleep(Duration::from_millis(10));
                        }
                    }
                }

                stopped.store(true, Ordering::SeqCst);
                eprintln!("[keyboard] thread exiting for {}", path.display());
            });

            handles.push(handle);
        }

        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    pub fn start(&self) -> Result<(), Box<dyn std::error::Error>> {
        if self.running.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.running.store(true, Ordering::SeqCst);
        self.stopped.store(false, Ordering::SeqCst);
        eprintln!("[keyboard] raw input not supported on this platform");
        Ok(())
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        let mut handles = self.thread_handles.lock().unwrap();
        for handle in handles.drain(..) {
            let _ = handle.join();
        }
        self.stopped.store(true, Ordering::SeqCst);
    }
}

impl Default for Monitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop();
    }
}
