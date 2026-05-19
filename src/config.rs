use std::path::Path;
use std::io::Read;
use std::fs;
use std::sync::mpsc::channel;
use std::time::Duration;
use notify::Watcher;

#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    Drum,
    Melodic,
    Chime,
    Silent,
}

impl Default for Mode {
    fn default() -> Self { Mode::Drum }
}

impl std::fmt::Display for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Mode::Drum => write!(f, "drum"),
            Mode::Melodic => write!(f, "melodic"),
            Mode::Chime => write!(f, "chime"),
            Mode::Silent => write!(f, "silent"),
        }
    }
}

impl std::str::FromStr for Mode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "drum" => Ok(Mode::Drum),
            "melodic" => Ok(Mode::Melodic),
            "chime" => Ok(Mode::Chime),
            "silent" => Ok(Mode::Silent),
            _ => Err(format!("unknown mode: {}", s)),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub mode: Mode,
    #[doc(hidden)]
    pub sample_bank_path: std::path::PathBuf,
    pub buffer_size: u32,
    pub volume: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Drum,
            sample_bank_path: dirs::config_dir()
                .unwrap_or_else(|| std::path::PathBuf::from("."))
                .join("musical_keyboard")
                .join("samples"),
            buffer_size: 512,
            volume: 0.8,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Config::default());
        }
        let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
        let mut contents = String::new();
        file.read_to_string(&mut contents).map_err(|e| e.to_string())?;
        Self::parse(&contents)
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        let mut config = Config::default();
        for line in s.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') { continue }
            if let Some((key, val)) = line.split_once('=') {
                let key = key.trim();
                let val = val.trim().trim_matches('"');
                match key {
                    "mode" => { config.mode = val.parse().map_err(|e: String| e)?; }
                    "buffer_size" => { if let Ok(v) = val.parse() { config.buffer_size = v; } }
                    "volume" => { if let Ok(v) = val.parse::<f32>() { config.volume = v.clamp(0.0, 1.0); } }
                    "sample_bank_path" => { config.sample_bank_path = Path::new(val).to_path_buf(); }
                    _ => {}
                }
            }
        }
        Ok(config)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, self.to_toml()).map_err(|e| e.to_string())
    }

    pub fn to_toml(&self) -> String {
        format!(
            "mode = \"{}\"\nbuffer_size = {}\nvolume = {:.2}\nsample_bank_path = \"{}\"\n",
            self.mode, self.buffer_size, self.volume, self.sample_bank_path.display()
        )
    }
}

pub struct ConfigLoader {
    path: std::path::PathBuf,
    config: parking_lot::RwLock<Config>,
}

impl ConfigLoader {
    pub fn new(path: &Path) -> Self {
        let config = Self::load_from_path(path).unwrap_or_else(|e| {
            log::warn!("Config load failed (using default): {}", e);
            Config::default()
        });

        if !path.exists() {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(path, config.to_toml());
        }

        Self {
            path: path.to_path_buf(),
            config: parking_lot::RwLock::new(config),
        }
    }

    fn load_from_path(path: &Path) -> Result<Config, String> {
        if !path.exists() {
            return Ok(Config::default());
        }
        let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
        let mut contents = String::new();
        file.read_to_string(&mut contents).map_err(|e| e.to_string())?;
        Config::parse(&contents)
    }

    pub fn load(&self) -> Result<Config, String> {
        Self::load_from_path(&self.path)
    }

    pub fn get(&self) -> Config {
        self.config.read().clone()
    }

    pub fn set_mode(&self, mode: Mode) {
        self.config.write().mode = mode;
    }

    pub fn set_volume(&self, volume: f32) {
        self.config.write().volume = volume.clamp(0.0, 1.0);
    }

    pub fn start_watcher(&self) {
        let path = self.path.clone();
        let config = std::sync::Arc::new(parking_lot::RwLock::new(self.config.read().clone()));
        let config_for_watcher = config.clone();

        std::thread::spawn(move || {
            let (tx, rx) = channel();
            let mut watcher = match notify::recommended_watcher(tx) {
                Ok(w) => w,
                Err(e) => {
                    log::error!("notify watcher creation failed: {}", e);
                    return;
                }
            };

            if let Err(e) = watcher.watch(&path, notify::RecursiveMode::NonRecursive) {
                log::error!("notify watch failed: {}", e);
                return;
            }

            log::info!("config watcher active on {}", path.display());

            loop {
                match rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(Ok(notify::Event { kind: notify::EventKind::Modify(_), .. })) => {
                        log::info!("config file changed, reloading...");
                        match Self::load_from_path(&path) {
                            Ok(new_config) => {
                                let mut guard = config_for_watcher.write();
                                guard.mode = new_config.mode;
                                guard.volume = new_config.volume;
                                guard.buffer_size = new_config.buffer_size;
                                drop(guard);
                                log::info!("config reloaded successfully");
                            }
                            Err(e) => {
                                log::error!("config reload failed: {}", e);
                            }
                        }
                    }
                    Ok(Err(e)) => {
                        log::error!("notify error: {}", e);
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        continue;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        log::info!("config watcher channel disconnected");
                        break;
                    }
                    _ => {}
                }
            }
        });
    }
}