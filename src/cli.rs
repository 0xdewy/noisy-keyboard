use std::sync::Arc;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::{Config, Mode};
use crate::sound_engine::SoundEngine;

pub struct Cli {
    config: Arc<parking_lot::RwLock<Config>>,
    sound_engine: Arc<parking_lot::RwLock<SoundEngine>>,
    socket_path: std::path::PathBuf,
    socket_shutdown: Arc<AtomicBool>,
}

impl Cli {
    pub fn new(
        config: Arc<parking_lot::RwLock<Config>>,
        sound_engine: Arc<parking_lot::RwLock<SoundEngine>>,
        socket_shutdown: Arc<AtomicBool>,
    ) -> Self {
        let socket_path = dirs::config_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("musical_keyboard")
            .join("musical_keyboard.sock");

        if let Some(parent) = socket_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        Self { config, sound_engine, socket_path, socket_shutdown }
    }

    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    pub fn handle_command(&self, cmd: &str) -> String {
        let cmd = cmd.trim();
        if cmd.is_empty() {
            return r#"{"error": "empty command"}"#.to_string();
        }

        if let Some(rest) = cmd.strip_prefix("volume ").filter(|s| !s.is_empty()) {
            match rest.trim().parse::<f32>() {
                Ok(v) => {
                    let vol = v.clamp(0.0, 1.0);
                    self.config.write().volume = vol;
                    self.sound_engine.write().set_volume(vol);
                    return format!(r#"{{"volume": {:.2}}}"#, vol);
                }
                Err(_) => return r#"{"error": "volume expects a number 0.0–1.0"}"#.to_string(),
            }
        }

        let config = self.config.read();

        match cmd {
            "status" => {
                format!(
                    r#"{{"mode": "{}", "volume": {:.2}}}"#,
                    config.mode, config.volume
                )
            }
            "toggle" => {
                drop(config);
                let mut cfg = self.config.write();
                cfg.mode = match cfg.mode {
                    Mode::Drum => Mode::Melodic,
                    Mode::Melodic => Mode::Chime,
                    Mode::Chime => Mode::Silent,
                    Mode::Silent => Mode::Drum,
                };
                format!(r#"{{"mode": "{}"}}"#, cfg.mode)
            }
            "volume" => {
                format!(r#"{{"volume": {:.2}}}"#, config.volume)
            }
            "quit" => {
                self.socket_shutdown.store(true, Ordering::SeqCst);
                r#"{"status": "shutting down"}"#.to_string()
            }
            _ => {
                format!(r#"{{"error": "unknown command: {}"}}"#, cmd)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_toggle_mode() {
        let config = Arc::new(parking_lot::RwLock::new(Config::default()));
        let sound_engine = Arc::new(parking_lot::RwLock::new(
            SoundEngine::new().expect("SoundEngine::new() should not fail in tests")
        ));
        let shutdown = Arc::new(AtomicBool::new(false));
        let cli = Cli::new(config.clone(), sound_engine, shutdown);

        assert_eq!(config.read().mode, Mode::Drum);
        cli.handle_command("toggle");
        assert_eq!(config.read().mode, Mode::Melodic);
    }
}