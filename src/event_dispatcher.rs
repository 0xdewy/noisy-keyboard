use std::sync::Arc;
use parking_lot::RwLock;

use crate::config::Config;

// D Major Trinity — tonal anchors for the acoustic trinity
// Delete = D2 (73.42Hz, fundamental, weight and consequence)
// Enter = D3/F#3/A3/D4 (resonant arrival — D major triad across two octaves)
// Tab = D5 (587.33Hz, bright octave of D, living breath)

fn is_letter_key(keycode: u32) -> bool {
    matches!(keycode,
        16|17|18|19|20|21|22|23|24|25|
        30|31|32|33|34|35|36|37|38|
        44|45|46|47|48|49|50
    )
}

fn is_space_key(keycode: u32) -> bool {
    keycode == 57
}

fn is_dot_key(keycode: u32) -> bool {
    keycode == 52
}

fn is_comma_key(keycode: u32) -> bool {
    keycode == 51
}

fn is_semicolon_key(keycode: u32) -> bool {
    keycode == 39
}

fn is_closing_punctuation(keycode: u32) -> bool {
    matches!(keycode, 26|27|43|53|12|13|55)
}

fn is_enter_key(keycode: u32) -> bool {
    keycode == 28
}

fn is_delete_key(keycode: u32) -> bool {
    matches!(keycode, 14|111)
}

fn is_escape_key(keycode: u32) -> bool {
    keycode == 1
}

fn is_tab_key(keycode: u32) -> bool {
    keycode == 15
}

fn is_question_mark_key(keycode: u32) -> bool {
    keycode == 40
}

fn is_special_loud(keycode: u32) -> bool {
    matches!(keycode, 53|43|12|13|55)
}

#[derive(Clone, Debug)]
pub struct KeyEvent {
    pub keycode: u32,
    pub pressed: bool,
}

#[derive(Clone, Debug)]
pub enum SoundFilter {
    DrumsOnly,
    MelodicOnly,
}

pub struct EventDispatcher {
    config: Arc<RwLock<Config>>,
    sinks: Vec<Arc<dyn Fn(KeyEvent) + Send + Sync>>,
    sound_engine: Arc<RwLock<crate::sound_engine::SoundEngine>>,
    sound_filter: Option<SoundFilter>,
}

impl EventDispatcher {
    pub fn new(
        config: Arc<RwLock<Config>>,
        sound_engine: Arc<RwLock<crate::sound_engine::SoundEngine>>,
        sound_filter: Option<SoundFilter>,
    ) -> Self {
        Self {
            config,
            sinks: Vec::new(),
            sound_engine,
            sound_filter,
        }
    }

    pub fn add_sink<F>(&mut self, f: F) where F: Fn(KeyEvent) + Send + Sync + 'static {
        self.sinks.push(Arc::new(f));
    }

    pub fn on_key_event(&self, event: KeyEvent) {
        eprintln!("DISPATCHER: keycode={} pressed={}", event.keycode, event.pressed);
        if !event.pressed { return; }

        if self.config.read().mode == crate::config::Mode::Silent { return; }

        if let Some(ref filter) = self.sound_filter {
            match filter {
                SoundFilter::DrumsOnly => { self.play_drum(event.clone()); }
                SoundFilter::MelodicOnly => {
                    let mode = self.config.read().mode.clone();
                    match mode {
                        crate::config::Mode::Melodic => self.play_note(event.clone()),
                        crate::config::Mode::Chime => self.play_chime(event.clone()),
                        crate::config::Mode::Drum => {},
                        crate::config::Mode::Silent => {},
                    }
                }
            }
            for sink in &self.sinks {
                sink(event.clone());
            }
            return;
        }

        if is_letter_key(event.keycode) {
            self.play_letter(event.clone());
        } else if is_space_key(event.keycode) {
            self.play_subtle_note(event.clone());
        } else if is_dot_key(event.keycode) {
            self.play_subtle_note(event.clone());
        } else if is_closing_punctuation(event.keycode) {
            self.play_mourning(event.clone());
        } else if is_enter_key(event.keycode) {
            self.play_adventurous(event.clone());
        } else if is_delete_key(event.keycode) {
            self.play_dark_heavy(event.clone());
        } else if is_escape_key(event.keycode) {
            self.play_escape(event.clone());
        } else if is_tab_key(event.keycode) {
            self.play_tab(event.clone());
        } else if is_semicolon_key(event.keycode) {
            self.play_full_melodic(event.clone());
        } else if is_comma_key(event.keycode) {
            self.play_full_melodic(event.clone());
        } else if is_question_mark_key(event.keycode) {
            self.play_questioning(event.clone());
        } else if is_special_loud(event.keycode) {
            self.play_full_melodic(event.clone());
        } else {
            self.play_letter(event.clone());
        }

        for sink in &self.sinks {
            sink(event.clone());
        }
    }

    fn play_letter(&self, event: KeyEvent) {
        let params = crate::synth::chime_params(event.keycode);
        eprintln!("PLAY_LETTER: keycode={} freq={}", event.keycode, params.frequency);
        self.sound_engine.read().play_synth(&params);
        eprintln!("PLAY_LETTER: queued");
    }

    fn play_subtle_note(&self, event: KeyEvent) {
        let sample_rate = 44100;
        let params = crate::synth::SynthParams {
            waveform: crate::synth::Waveform::Sine,
            frequency: 523.25,
            duration_ms: 180,
            attack: 0.005,
            decay: 0.08,
            sustain: 0.0,
            release: 0.4,
            velocity: 0.35,
        };
        let primary = crate::synth::AudioSample::render(&params, sample_rate);

        let reverb_params = crate::synth::SynthParams {
            waveform: crate::synth::Waveform::Sine,
            frequency: 523.25,
            duration_ms: 220,
            attack: 0.01,
            decay: 0.1,
            sustain: 0.0,
            release: 0.5,
            velocity: 0.2,
        };
        let reverb = crate::synth::AudioSample::render(&reverb_params, sample_rate);

        let mut combined = primary.data;
        let reverb_offset = (sample_rate / 50) as usize;
        for i in 0..reverb.data.len().saturating_sub(reverb_offset) {
            let idx = i + reverb_offset;
            if idx < combined.len() {
                combined[idx] = (combined[idx] + reverb.data[i] * 0.5).clamp(-1.0, 1.0);
            }
        }

        let result = crate::synth::AudioSample { data: combined, sample_rate, channels: 1 };
        eprintln!("PLAY_SUBTLE: keycode={} freq={} with reverb", event.keycode, params.frequency);
        self.sound_engine.read().play(&result);
        eprintln!("PLAY_SUBTLE: queued");
    }

    fn play_full_melodic(&self, event: KeyEvent) {
        let params = crate::synth::note_params(event.keycode);
        eprintln!("PLAY_FULL: keycode={} freq={}", event.keycode, params.frequency);
        self.sound_engine.read().play_synth(&params);
        eprintln!("PLAY_FULL: queued");
    }

    fn play_mourning(&self, event: KeyEvent) {
        let freq = crate::synth::midi_note_to_frequency(55);
        let params = crate::synth::SynthParams {
            waveform: crate::synth::Waveform::Sine,
            frequency: freq,
            duration_ms: 400,
            attack: 0.015,
            decay: 0.15,
            sustain: 0.0,
            release: 0.3,
            velocity: 0.55,
        };
        eprintln!("PLAY_MOURNING: keycode={} freq={}", event.keycode, freq);
        self.sound_engine.read().play_synth(&params);
        eprintln!("PLAY_MOURNING: queued");
    }

    fn play_questioning(&self, event: KeyEvent) {
        let sample_rate = 44100;

        let rise1_ms = 130u32;
        let rise2_ms = 180u32;
        let fall_ms = 190u32;

        let sub_ms = 10u32;
        let mut combined_data = Vec::new();

        for i in 0..(rise1_ms / sub_ms) {
            let t = i as f32 / (rise1_ms / sub_ms) as f32;
            let freq_i = 440.0 + (240.0 * t);
            let env = 0.45 + (0.35 * t);
            let params = crate::synth::SynthParams {
                waveform: crate::synth::Waveform::Sine,
                frequency: freq_i,
                duration_ms: sub_ms,
                attack: 0.008,
                decay: 0.04,
                sustain: 0.0,
                release: 0.03,
                velocity: env,
            };
            let seg = crate::synth::AudioSample::render(&params, sample_rate);
            combined_data.extend_from_slice(&seg.data);
        }

        for i in 0..(rise2_ms / sub_ms) {
            let t = i as f32 / (rise2_ms / sub_ms) as f32;
            let freq_i = 680.0 + (440.0 * t);
            let env = 0.8 + (0.15 * t);
            let params = crate::synth::SynthParams {
                waveform: crate::synth::Waveform::Sine,
                frequency: freq_i,
                duration_ms: sub_ms,
                attack: 0.001,
                decay: 0.025,
                sustain: 0.0,
                release: 0.025,
                velocity: env,
            };
            let seg = crate::synth::AudioSample::render(&params, sample_rate);
            combined_data.extend_from_slice(&seg.data);
        }

        let fall_start_freq = 1120.0;
        for i in 0..(fall_ms / sub_ms) {
            let t = i as f32 / (fall_ms / sub_ms) as f32;
            let freq_i = fall_start_freq - (100.0 * t);
            let env = 0.95 - (0.25 * t);
            let vibrato = (2.0 * std::f32::consts::PI * 7.0 * t * (sub_ms as f32 / 1000.0)).sin() * 8.0;
            let params = crate::synth::SynthParams {
                waveform: crate::synth::Waveform::Sine,
                frequency: freq_i + vibrato,
                duration_ms: sub_ms,
                attack: 0.001,
                decay: 0.04,
                sustain: 0.0,
                release: 0.06,
                velocity: env,
            };
            let seg = crate::synth::AudioSample::render(&params, sample_rate);
            combined_data.extend_from_slice(&seg.data);
        }

        let result = crate::synth::AudioSample { data: combined_data, sample_rate, channels: 1 };
        eprintln!("PLAY_QUESTIONING: keycode={} rising-then-falling with full question contour", event.keycode);
        self.sound_engine.read().play(&result);
        eprintln!("PLAY_QUESTIONING: queued");
    }

    fn play_adventurous(&self, event: KeyEvent) {
        let sample_rate = 44100;
        let chord_ms = 750;
        let chord_samples = ((chord_ms as f32 / 1000.0) * sample_rate as f32) as usize;

        // D major chord across two octaves: root, major third, perfect fifth, octave
        let chord: [(f32, f32); 4] = [
            (146.83, 0.38), // D3  — foundation, felt in the chest
            (185.00, 0.22), // F#3 — major third, warmth and emotion
            (220.00, 0.30), // A3  — perfect fifth, openness and stability
            (293.66, 0.26), // D4  — octave, clarity and air
        ];

        let mut dry = vec![0.0f32; chord_samples];

        for (fundamental, velocity) in &chord {
            let f = *fundamental;
            let harmonics = [
                (f, 1.00),
                (f * 2.0, 0.50),
                (f * 3.0, 0.25),
                (f * 4.0, 0.12),
                (f * 5.0, 0.06),
            ];

            for (freq, harmonic_weight) in &harmonics {
                let params = crate::synth::SynthParams {
                    waveform: crate::synth::Waveform::Sine,
                    frequency: *freq,
                    duration_ms: chord_ms,
                    attack: 0.003,
                    decay: 0.12,
                    sustain: 0.45,
                    release: 0.50,
                    velocity: *velocity * *harmonic_weight,
                };
                let rendered = crate::synth::AudioSample::render(&params, sample_rate);
                for (i, s) in rendered.data.iter().enumerate() {
                    dry[i] += s;
                }
            }
        }

        // Normalize dry to 0.75 peak — headroom for reverb
        let dry_peak = dry.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
        let scale = 0.75 / dry_peak.max(1.0);
        for s in &mut dry {
            *s *= scale;
        }

        // Reverb taps: 12 exponentially spaced reflections with per-tap darkening.
        // Tap amplitudes follow 0.7^n rolloff; each successive tap is darkened (×0.92)
        // simulating high-frequency absorption as sound travels through the room.
        // Taps are panned outward: early reflections near center, late reflections wide.
        let tap_delays_ms: [f32; 12] = [
            30.0, 60.0, 100.0, 150.0, 210.0, 280.0, 360.0, 450.0, 550.0, 660.0, 780.0, 910.0,
        ];

        // Extend dry to capture full reverb tail. The latest tap (910ms) reflects
        // dry content into the tail; output must extend past chord end to include it.
        let max_tap_ms = tap_delays_ms[11];
        let max_tap_samples = ((max_tap_ms / 1000.0) * sample_rate as f32) as usize;
        let total_out = chord_samples + max_tap_samples;

        let mut dry_ext = vec![0.0f32; total_out];
        dry_ext[..chord_samples].copy_from_slice(&dry);

        // Stereo wet: progressive panning — each tap spreads further outward
        let mut wet_l = vec![0.0f32; total_out];
        let mut wet_r = vec![0.0f32; total_out];

        for (n, delay_ms) in tap_delays_ms.iter().enumerate() {
            let n_i32 = n as i32;
            let base_amp = 0.15 * 0.7f32.powi(n_i32) * 0.92f32.powi(n_i32);

            // Progressive pan: early taps (n 0-2) stay near center,
            // late taps (n 9-11) spread wide (±0.60)
            let pan = 0.10 + (n as f32 / 11.0) * 0.50;
            let pan_l = if n % 2 == 0 { base_amp * (1.0 - pan) } else { base_amp * pan };
            let pan_r = if n % 2 == 0 { base_amp * pan } else { base_amp * (1.0 - pan) };

            let offset = ((*delay_ms / 1000.0) * sample_rate as f32) as usize;
            for i in 0..total_out.saturating_sub(offset) {
                wet_l[i + offset] += dry_ext[i] * pan_l;
                wet_r[i + offset] += dry_ext[i] * pan_r;
            }
        }

        // Blend: dry occupies center, wet blooms outward. tanh soft saturation.
        let mut data = Vec::with_capacity(total_out * 2);
        for i in 0..total_out {
            let d = dry_ext[i];
            let left = (d + wet_l[i] * 0.5).tanh();
            let right = (d + wet_r[i] * 0.5).tanh();
            data.push(left);
            data.push(right);
        }

        let result = crate::synth::AudioSample { data, sample_rate, channels: 2 };
        eprintln!("PLAY_ADVENTUROUS: keycode={} D major resonant chord D3/F#3/A3/D4 with stereo reverb", event.keycode);
        self.sound_engine.read().play(&result);
        eprintln!("PLAY_ADVENTUROUS: queued");
    }

    fn play_dark_heavy(&self, event: KeyEvent) {
        let sample_rate = 44100;
        let sub_freq = 36.71;  // D2 sub-bass — the foundation, felt in the chest
        let saw_freq = 36.71;   // D2 sawtooth at sub-bass octave — harmonics stay deep, not midrange

        // Sub-bass: immediate, dominant, builds weight
        let sub_params = crate::synth::SynthParams {
            waveform: crate::synth::Waveform::Sine,
            frequency: sub_freq,
            duration_ms: 550,
            attack: 0.008,  // Slow attack — sound builds in the chest
            decay: 0.4,
            sustain: 0.0,
            release: 0.6,
            velocity: 0.85,  // Dominant — the foundation of authority
        };
        let sub_sample = crate::synth::AudioSample::render(&sub_params, sample_rate);

        // Sawtooth at sub-bass octave: harmonics stay below 150Hz, no midrange competition
        let saw_delay_ms = 8u32;
        let saw_delay_samples = (saw_delay_ms as f32 / 1000.0 * sample_rate as f32) as usize;
        let saw_params = crate::synth::SynthParams {
            waveform: crate::synth::Waveform::Sawtooth,
            frequency: saw_freq,
            duration_ms: 500,
            attack: 0.015,  // Slower attack than sub-bass
            decay: 0.35,
            sustain: 0.0,
            release: 0.5,
            velocity: 0.35,  // Quiet — rides on sub-bass, doesn't fight it
        };
        let saw_sample = crate::synth::AudioSample::render(&saw_params, sample_rate);

        let mut combined = vec![0.0f32; sub_sample.data.len().max(saw_sample.data.len() + saw_delay_samples)];

        // Sub-bass fills the array first — immediate substrate at t=0
        for i in 0..sub_sample.data.len() {
            combined[i] = sub_sample.data[i];
        }
        // Sawtooth arrives after delay, mixes quietly
        for i in 0..saw_sample.data.len() {
            let idx = i + saw_delay_samples;
            if idx < combined.len() {
                combined[idx] = (combined[idx] + saw_sample.data[i] * 0.4).clamp(-1.0, 1.0);
            }
        }

        let result = crate::synth::AudioSample { data: combined, sample_rate, channels: 1 };
        eprintln!("PLAY_DARK: keycode={} D2 sub-bass dominant at 36.71Hz with delayed sawtooth ride", event.keycode);
        self.sound_engine.read().play(&result);
        eprintln!("PLAY_DARK: queued");
    }

    fn play_escape(&self, event: KeyEvent) {
        let params = crate::synth::SynthParams {
            waveform: crate::synth::Waveform::Square,
            frequency: 880.0,
            duration_ms: 80,
            attack: 0.001,
            decay: 0.06,
            sustain: 0.0,
            release: 0.12,
            velocity: 0.7,
        };
        eprintln!("PLAY_ESCAPE: keycode={} freq={}", event.keycode, params.frequency);
        self.sound_engine.read().play_synth(&params);
        eprintln!("PLAY_ESCAPE: queued");
    }

    fn play_tab(&self, event: KeyEvent) {
        let sample_rate = 44100;
        let base_freq = 587.33; // D5 — bright octave of D
        let total_ms = 150u32;
        let sub_ms = 5u32;
        let total_segments = (total_ms / sub_ms) as usize;
        let attack_segments = (12u32 / sub_ms) as usize;

        let mut combined_data = Vec::new();

        // Primary voice with breathing vibrato and drifting phase
        for i in 0..total_segments {
            let t = i as f32 / total_segments as f32;

            // Breathing vibrato: rate drifts 4-6Hz, depth breathes 4-10Hz
            let vibrato_rate = 5.0 + 1.0 * (2.0 * t - 1.0);  // 4Hz at start, 6Hz at end
            let vibrato_depth = 7.0 + 3.0 * (2.0 * t - 1.0).abs();  // 4Hz at center, 10Hz at edges
            let phase_drift = std::f32::consts::FRAC_PI_2 + 0.4 * t;  // drifts from π/2 toward π

            let vibrato = (2.0 * std::f32::consts::PI * vibrato_rate * t * (total_ms as f32 / 1000.0) + phase_drift).sin() * vibrato_depth;
            let freq_i = base_freq + vibrato;

            let vel = if i < attack_segments {
                0.5 * (i as f32 / attack_segments as f32).min(1.0)
            } else {
                0.5
            };

            let params = crate::synth::SynthParams {
                waveform: crate::synth::Waveform::Sine,
                frequency: freq_i,
                duration_ms: sub_ms,
                attack: 0.001,
                decay: 0.04,
                sustain: 0.0,
                release: 0.02,
                velocity: vel,
            };
            let seg = crate::synth::AudioSample::render(&params, sample_rate);
            combined_data.extend_from_slice(&seg.data);
        }

        // Chorus layer: drifts ±2Hz, breathes in amplitude, not a static shadow
        let chorus_start_sample = (8u32 as f32 / 1000.0 * sample_rate as f32) as usize;
        let chorus_base = base_freq + 3.0;  // starts near +3Hz
        let chorus_segments = ((total_ms - 8) / sub_ms) as usize;
        let _chorus_len = ((chorus_segments as f32 / chorus_segments as f32) * 1.2) as usize;

        for i in 0..chorus_segments {
            let t = i as f32 / chorus_segments as f32;
            let chorus_freq_drift = 3.0 * (2.0 * t - 1.0);  // drifts -3Hz to +3Hz
            let chorus_amp_breath = 0.15 + 0.1 * (2.0 * t - 1.0).abs();  // breathes 0.05 to 0.25

            let chorus_params = crate::synth::SynthParams {
                waveform: crate::synth::Waveform::Sine,
                frequency: chorus_base + chorus_freq_drift,
                duration_ms: sub_ms,
                attack: 0.001,
                decay: 0.04,
                sustain: 0.0,
                release: 0.02,
                velocity: chorus_amp_breath,
            };
            let chorus_seg = crate::synth::AudioSample::render(&chorus_params, sample_rate);

            let idx = chorus_start_sample + i * (sub_ms as f32 / 1000.0 * sample_rate as f32) as usize;
            for j in 0..chorus_seg.data.len() {
                let actual_idx = idx + j;
                if actual_idx < combined_data.len() {
                    combined_data[actual_idx] = (combined_data[actual_idx] + chorus_seg.data[j]).clamp(-1.0, 1.0);
                }
            }
        }

        let result = crate::synth::AudioSample { data: combined_data, sample_rate, channels: 1 };
        eprintln!("PLAY_TAB: keycode={} D5 breathing vibrato with drifting chorus", event.keycode);
        self.sound_engine.read().play(&result);
        eprintln!("PLAY_TAB: queued");
    }

    fn play_drum(&self, event: KeyEvent) {
        let params = crate::synth::drum_params(event.keycode);
        eprintln!("PLAY_DRAM: keycode={} freq={} waveform={}", event.keycode, params.frequency, params.waveform);
        self.sound_engine.read().play_synth(&params);
        eprintln!("PLAY_DRAM: queued");
    }

    fn play_note(&self, event: KeyEvent) {
        let params = crate::synth::note_params(event.keycode);
        eprintln!("PLAY_NOTE: keycode={} freq={}", event.keycode, params.frequency);
        self.sound_engine.read().play_synth(&params);
        eprintln!("PLAY_NOTE: queued");
    }

    fn play_chime(&self, event: KeyEvent) {
        let params = crate::synth::chime_params(event.keycode);
        eprintln!("PLAY_CHIME: keycode={} freq={}", event.keycode, params.frequency);
        self.sound_engine.read().play_synth(&params);
        eprintln!("PLAY_CHIME: queued");
    }
}

impl Clone for EventDispatcher {
    fn clone(&self) -> Self {
        Self {
            config: self.config.clone(),
            sinks: Vec::new(),
            sound_engine: self.sound_engine.clone(),
            sound_filter: self.sound_filter.clone(),
        }
    }
}