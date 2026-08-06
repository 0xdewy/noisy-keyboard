use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::SampleFormat;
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
                eprintln!("[audio] thread error: {}", e);
            }
        });

        // If the audio thread fails to start it drops confirm_tx without sending,
        // causing recv() to return Err — which map_err converts to a visible error.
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

fn build_stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    ring: Arc<std::sync::Mutex<VecDeque<f32>>>,
    volume: Arc<AtomicU32>,
    channels: usize,
) -> Result<cpal::Stream, Box<dyn std::error::Error>> {
    let err_fn = |e: cpal::StreamError| eprintln!("[audio] stream error: {}", e);
    let cfg: cpal::StreamConfig = config.clone().into();

    let stream = match config.sample_format() {
        SampleFormat::F32 => {
            let vol_cb  = volume.clone();
            let ring_cb = ring.clone();
            device.build_output_stream(
                &cfg,
                move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    let vol = vol_cb.load(Ordering::SeqCst) as f32 / 100.0;
                    let mut q = ring_cb.lock().unwrap();
                    for frame in out.chunks_mut(channels) {
                        for ch in frame.iter_mut() {
                            *ch = q.pop_front().unwrap_or(0.0) * vol;
                        }
                    }
                },
                err_fn,
                None,
            )?
        }
        SampleFormat::I16 => {
            let vol_cb  = volume.clone();
            let ring_cb = ring.clone();
            device.build_output_stream(
                &cfg,
                move |out: &mut [i16], _: &cpal::OutputCallbackInfo| {
                    let vol = vol_cb.load(Ordering::SeqCst) as f32 / 100.0;
                    let mut q = ring_cb.lock().unwrap();
                    for frame in out.chunks_mut(channels) {
                        for ch in frame.iter_mut() {
                            let s = q.pop_front().unwrap_or(0.0) * vol;
                            *ch = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                        }
                    }
                },
                err_fn,
                None,
            )?
        }
        SampleFormat::U16 => {
            let vol_cb  = volume.clone();
            let ring_cb = ring.clone();
            device.build_output_stream(
                &cfg,
                move |out: &mut [u16], _: &cpal::OutputCallbackInfo| {
                    let vol = vol_cb.load(Ordering::SeqCst) as f32 / 100.0;
                    let mut q = ring_cb.lock().unwrap();
                    for frame in out.chunks_mut(channels) {
                        for ch in frame.iter_mut() {
                            let s = q.pop_front().unwrap_or(0.0) * vol;
                            *ch = ((s.clamp(-1.0, 1.0) + 1.0) * 0.5 * u16::MAX as f32) as u16;
                        }
                    }
                },
                err_fn,
                None,
            )?
        }
        fmt => return Err(format!("unsupported sample format: {:?}", fmt).into()),
    };

    Ok(stream)
}

fn audio_thread(
    rx: Receiver<Command>,
    volume: Arc<AtomicU32>,
    confirm_tx: Sender<()>,
    active: Arc<AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    let host = cpal::default_host();

    // No confirm_tx.send() in error paths here — dropping confirm_tx signals failure to new().
    let device = host.default_output_device()
        .ok_or("no output device available")?;

    let config = device.default_output_config()
        .map_err(|e| format!("could not get default output config: {}", e))?;

    eprintln!(
        "[audio] device: {}",
        device.name().unwrap_or_else(|_| "unknown".to_string())
    );
    eprintln!(
        "[audio] format: {:?}  rate: {} Hz  ch: {}",
        config.sample_format(),
        config.sample_rate().0,
        config.channels()
    );

    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;

    let ring: Arc<std::sync::Mutex<VecDeque<f32>>> =
        Arc::new(std::sync::Mutex::new(VecDeque::with_capacity(RING_SIZE)));

    let stream = build_stream(&device, &config, ring.clone(), volume.clone(), channels)
        .map_err(|e| format!("stream build error: {}", e))?;

    stream.play()?;

    // Only send confirmation AFTER the stream is successfully playing.
    confirm_tx.send(())?;

    eprintln!("[audio] stream started  {} Hz  {} ch", sample_rate, channels);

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
                eprintln!("[audio] thread stopping");
                break;
            }
        }
    }

    Ok(())
}
