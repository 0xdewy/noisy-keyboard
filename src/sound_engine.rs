use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicBool, Ordering};
use std::sync::mpsc::{Sender, Receiver, channel};
use std::thread;
use std::collections::VecDeque;

use crate::synth::{AudioSample, SynthParams};

const RING_SIZE: usize = 8192;

pub struct SoundEngine {
    command_tx: Sender<Command>,
    volume: Arc<AtomicU32>,
    active: Arc<AtomicBool>,
}

enum Command {
    Play(AudioSample),
    PlaySynth(SynthParams),
    SetVolume(f32),
    Resume,
    Stop,
}

impl SoundEngine {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let (tx, rx) = channel();
        let (confirm_tx, confirm_rx) = channel();
        let volume = Arc::new(AtomicU32::new(80));
        let volume_thread = volume.clone();
        let active = Arc::new(AtomicBool::new(true));
        let active_thread = active.clone();

        thread::spawn(move || {
            let result = audio_thread(rx, volume_thread, confirm_tx, active_thread);
            if let Err(e) = result {
                log::error!("audio thread error: {}", e);
            }
        });

        confirm_rx.recv().map_err(|_| "audio thread failed to start")?;

        Ok(Self { command_tx: tx, volume, active })
    }

    pub fn set_volume(&self, vol: f32) {
        let _ = self.command_tx.send(Command::SetVolume(vol));
    }

    pub fn start(&self) -> Result<(), Box<dyn std::error::Error>> {
        if self.active.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.active.store(true, Ordering::SeqCst);
        let _ = self.command_tx.send(Command::Resume);
        Ok(())
    }

    pub fn volume(&self) -> f32 {
        self.volume.load(Ordering::SeqCst) as f32 / 100.0
    }

    pub fn play(&self, sample: &AudioSample) {
        let _ = self.command_tx.send(Command::Play(sample.clone()));
    }

    pub fn play_synth(&self, params: &SynthParams) {
        let _ = self.command_tx.send(Command::PlaySynth(params.clone()));
    }

    pub fn stop(&self) {
        let _ = self.command_tx.send(Command::Stop);
    }
}

impl Default for SoundEngine {
    fn default() -> Self {
        Self::new().expect("SoundEngine::new() should not fail in tests")
    }
}

impl Drop for SoundEngine {
    fn drop(&mut self) {
        let _ = self.command_tx.send(Command::Stop);
    }
}

fn audio_thread(
    rx: Receiver<Command>,
    volume: Arc<AtomicU32>,
    confirm_tx: Sender<()>,
    active: Arc<AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    let host = cpal::default_host();
    let device = match host.default_output_device() {
        Some(d) => d,
        None => {
            confirm_tx.send(()).ok();
            return Err("no output device".into());
        }
    };

    let config = match device.default_output_config() {
        Ok(c) => c,
        Err(e) => {
            confirm_tx.send(()).ok();
            return Err(format!("audio config error: {}", e).into());
        }
    };

    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;

    let ring = Arc::new(std::sync::Mutex::new(VecDeque::with_capacity(RING_SIZE)));
    let vol_cb = volume.clone();
    let ring_cb = ring.clone();

    let stream = match device.build_output_stream(
        &config.into(),
        move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let vol = vol_cb.load(Ordering::SeqCst) as f32 / 100.0;
            let mut queue = ring_cb.lock().unwrap();
            for frame in out.chunks_mut(channels) {
                for ch in frame.iter_mut() {
                    *ch = queue.pop_front().unwrap_or(0.0) * vol;
                }
            }
        },
        |e| log::error!("stream error: {}", e),
        None,
    ) {
        Ok(s) => s,
        Err(e) => {
            confirm_tx.send(()).ok();
            return Err(format!("stream build error: {}", e).into());
        }
    };

    stream.play()?;

    confirm_tx.send(())?;

    log::info!("audio thread: {} Hz, {} ch", sample_rate, channels);

    loop {
        match rx.recv() {
            Ok(Command::Play(sample)) => {
                let vol = volume.load(Ordering::SeqCst) as f32 / 100.0;
                let mut queue = ring.lock().unwrap();
                let sample_channels = sample.channels as usize;
                if sample_channels == 1 {
                    for &s in &sample.data {
                        for _ in 0..channels {
                            if queue.len() < RING_SIZE { queue.push_back(s * vol); }
                        }
                    }
                } else {
                    for &s in &sample.data {
                        if queue.len() < RING_SIZE { queue.push_back(s * vol); }
                    }
                }
            }
            Ok(Command::PlaySynth(params)) => {
                let vol = volume.load(Ordering::SeqCst) as f32 / 100.0;
                let audio = AudioSample::render(&params, sample_rate);
                let mut queue = ring.lock().unwrap();
                for &s in &audio.data {
                    for _ in 0..channels {
                        if queue.len() < RING_SIZE { queue.push_back(s * vol); }
                    }
                }
            }
            Ok(Command::SetVolume(vol)) => {
                let v = ((vol * 100.0).round() as u32).min(100);
                volume.store(v, Ordering::SeqCst);
            }
            Ok(Command::Resume) => {
                if !active.load(Ordering::SeqCst) {
                    active.store(true, Ordering::SeqCst);
                }
                stream.play().ok();
            }
            Ok(Command::Stop) | Err(std::sync::mpsc::RecvError) => {
                log::info!("audio thread stopping");
                break;
            }
        }
    }

    Ok(())
}