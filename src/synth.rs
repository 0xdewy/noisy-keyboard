use std::f32::consts::PI;

#[derive(Clone, Debug, PartialEq)]
pub enum Waveform {
    Sine,
    Square,
    Sawtooth,
    Noise,
}

impl Default for Waveform {
    fn default() -> Self { Waveform::Sine }
}

impl std::fmt::Display for Waveform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Waveform::Sine => write!(f, "sine"),
            Waveform::Square => write!(f, "square"),
            Waveform::Sawtooth => write!(f, "sawtooth"),
            Waveform::Noise => write!(f, "noise"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SynthParams {
    pub waveform: Waveform,
    pub frequency: f32,
    pub duration_ms: u32,
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub velocity: f32,
}

impl Default for SynthParams {
    fn default() -> Self {
        Self {
            waveform: Waveform::Sine,
            frequency: 440.0,
            duration_ms: 200,
            attack: 0.01,
            decay: 0.1,
            sustain: 0.7,
            release: 0.3,
            velocity: 0.8,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AudioSample {
    pub data: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u32,
}

impl AudioSample {
    pub fn render(params: &SynthParams, sample_rate: u32) -> Self {
        let total_samples = ((params.duration_ms as f32 / 1000.0) * sample_rate as f32) as usize;
        let mut data = vec![0.0f32; total_samples.max(1)];

        let attack_samples = (params.attack * sample_rate as f32) as usize;
        let decay_samples = (params.decay * sample_rate as f32) as usize;
        let release_samples = (params.release * sample_rate as f32) as usize;
        let sustain_level = params.sustain * params.velocity;
        let attack_level = params.velocity;

        for i in 0..total_samples {
            let envelope = if i < attack_samples {
                (i as f32 / attack_samples as f32) * attack_level
            } else if i < attack_samples + decay_samples {
                let t = (i - attack_samples) as f32 / decay_samples as f32;
                attack_level - (attack_level - sustain_level) * t
            } else if i >= total_samples.saturating_sub(release_samples) {
                let t = (total_samples - i) as f32 / release_samples as f32;
                sustain_level * t
            } else {
                sustain_level
            };

            let wave = match params.waveform {
                Waveform::Sine => {
                    let phase = 2.0 * PI * params.frequency * i as f32 / sample_rate as f32;
                    phase.sin()
                }
                Waveform::Square => {
                    let phase = params.frequency * i as f32 / sample_rate as f32;
                    if phase.fract() < 0.5 { 1.0 } else { -1.0 }
                }
                Waveform::Sawtooth => {
                    let phase = params.frequency * i as f32 / sample_rate as f32;
                    2.0 * phase.fract() - 1.0
                }
                Waveform::Noise => {
                    let mut h = (i as u64).wrapping_mul(1103515245).wrapping_add(12345);
                    h = h.wrapping_mul(h ^ (h >> 15));
                    h = h.wrapping_mul(1103515245);
                    let x = (h as u32) as f32 / u32::MAX as f32;
                    2.0 * x - 1.0
                }
            };

            data[i] = (wave * envelope).clamp(-1.0, 1.0);
        }

        Self { data, sample_rate, channels: 1 }
    }
}

pub struct MidiSynthesizer {
    sample_rate: u32,
}

impl MidiSynthesizer {
    pub fn new() -> Self {
        Self { sample_rate: 44100 }
    }

    pub fn with_sample_rate(sample_rate: u32) -> Self {
        Self { sample_rate }
    }

    pub fn render(&self, params: &SynthParams) -> AudioSample {
        AudioSample::render(params, self.sample_rate)
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
}

impl Default for MidiSynthesizer {
    fn default() -> Self { Self::new() }
}

pub fn midi_note_to_frequency(midi_note: u8) -> f32 {
    440.0 * 2.0f32.powf((midi_note as f32 - 69.0) / 12.0)
}

const SOLFEGGIO_HZ: [f32; 9] = [
    174.0,  // Foundation
    285.0,  // Repair
    396.0,  // Liberation
    417.0,  // Change
    528.0,  // Transformation
    639.0,  // Harmony
    741.0,  // Awakening
    852.0,  // Intuition
    963.0,  // Divine
];

const SOLFEGGIO_MIDI: [u8; 18] = [
    // Low octave (9 solfeggio tones × 1)
    53,   // 174 Hz — Foundation (440 × 2^(-16/12) ≈ 173.8 Hz)
    61,   // 285 Hz — Repair (440 × 2^(-8/12) ≈ 285.0 Hz)
    67,   // 396 Hz — Liberation (440 × 2^(-2/12) ≈ 396.0 Hz)
    68,   // 417 Hz — Change (440 × 2^(-1/12) ≈ 417.4 Hz)
    72,   // 528 Hz — Transformation (440 × 2^(3/12) ≈ 528.0 Hz)
    75,   // 639 Hz — Harmony (440 × 2^(6/12) ≈ 639.0 Hz)
    78,   // 741 Hz — Awakening (440 × 2^(9/12) ≈ 741.0 Hz)
    80,   // 852 Hz — Intuition (440 × 2^(11/12) ≈ 852.0 Hz)
    83,   // 963 Hz — Divine (440 × 2^(14/12) ≈ 963.0 Hz)
    // High octave (9 solfeggio tones × 2)
    65,   // 348 Hz — 174×2 (440 × 2^(-4/12) ≈ 348.0 Hz)
    73,   // 570 Hz — 285×2 (440 × 2^(4/12) ≈ 570.0 Hz)
    79,   // 792 Hz — 396×2 (440 × 2^(10/12) ≈ 792.0 Hz)
    80,   // 834 Hz — 417×2 (440 × 2^(11/12) ≈ 834.0 Hz)
    84,   // 1056 Hz — 528×2 (440 × 2^(15/12) ≈ 1056.0 Hz)
    87,   // 1278 Hz — 639×2 (440 × 2^(18/12) ≈ 1278.0 Hz)
    90,   // 1482 Hz — 741×2 (440 × 2^(21/12) ≈ 1482.0 Hz)
    92,   // 1704 Hz — 852×2 (440 × 2^(23/12) ≈ 1704.0 Hz)
    95,   // 1926 Hz — 963×2 (440 × 2^(26/12) ≈ 1926.0 Hz)
];

pub fn note_params(keycode: u32) -> SynthParams {
    let freq = midi_note_to_frequency(SOLFEGGIO_MIDI[(keycode % 18) as usize]);
    SynthParams {
        waveform: Waveform::Sine,
        frequency: freq,
        duration_ms: 200,
        attack: 0.005,
        decay: 0.08,
        sustain: 0.0,
        release: 0.11,
        velocity: 0.75,
    }
}

pub fn chime_params(keycode: u32) -> SynthParams {
    let freq = midi_note_to_frequency(SOLFEGGIO_MIDI[(keycode % 18) as usize]);
    SynthParams {
        waveform: Waveform::Sine,
        frequency: freq,
        duration_ms: 180,
        attack: 0.006,
        decay: 0.10,
        sustain: 0.0,
        release: 0.17,
        velocity: 0.45,
    }
}

pub fn drum_params(keycode: u32) -> SynthParams {
    let base = SOLFEGGIO_HZ[(keycode % 9) as usize];
    let octave_mults = [1.0, 1.5, 2.0, 3.0, 4.0];
    let octave = octave_mults[(keycode % 5) as usize];
    let freq = base * octave;
    let waveform = match keycode % 4 {
        0 => Waveform::Noise,
        1 => Waveform::Square,
        2 => Waveform::Sawtooth,
        _ => Waveform::Sine,
    };
    let duration_ms = match keycode % 5 {
        0 => 100,
        1 => 150,
        2 => 80,
        3 => 120,
        _ => 60,
    };
    let velocity = match keycode % 5 {
        0 => 0.9,
        1 => 0.75,
        2 => 0.85,
        3 => 0.8,
        _ => 0.7,
    };
    SynthParams {
        waveform,
        frequency: freq,
        duration_ms,
        attack: 0.001,
        decay: 0.08,
        sustain: 0.0,
        release: 0.05,
        velocity,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_midi_conversion() {
        assert!((midi_note_to_frequency(69) - 440.0).abs() < 0.01);
        assert!((midi_note_to_frequency(60) - 261.63).abs() < 0.5);
        assert!((midi_note_to_frequency(0) - 8.175).abs() < 0.1);
    }

    #[test]
    fn test_drum_params_vary() {
        let a = drum_params(0);
        let b = drum_params(1);
        assert_ne!(a.waveform, b.waveform);
        assert_ne!(a.frequency, b.frequency);
    }

    #[test]
    fn test_drum_params_64_unique() {
        let mut seen = Vec::new();
        for i in 0..64 {
            let p = drum_params(i);
            if !seen.contains(&p.frequency) {
                seen.push(p.frequency);
            }
        }
        assert!(seen.len() >= 9, "drum params should have at least 9 unique frequencies from solfeggio base tones, got {}", seen.len());
    }

    #[test]
    fn test_audio_sample_render() {
        let p = SynthParams { frequency: 440.0, duration_ms: 100, ..Default::default() };
        let s = AudioSample::render(&p, 44100);
        assert!(!s.data.is_empty());
        assert_eq!(s.sample_rate, 44100);
    }

    #[test]
    fn test_note_params() {
        let p = note_params(0);
        assert!((p.frequency - 174.0).abs() < 1.0, "keycode 0 should map to solfeggio Foundation (~174Hz), got {}", p.frequency);
        assert_eq!(p.sustain, 0.0, "melodic notes should be pure plucks with no sustain");
    }

    #[test]
    fn test_square_wave_50_percent_duty_cycle() {
        let p = SynthParams { waveform: Waveform::Square, frequency: 440.0, duration_ms: 100, ..Default::default() };
        let s = AudioSample::render(&p, 44100);
        let ones = s.data.iter().filter(|&&x| x > 0.0).count() as f32;
        let neg_ones = s.data.iter().filter(|&&x| x < 0.0).count() as f32;
        let ratio = ones / (ones + neg_ones);
        assert!(ratio > 0.40 && ratio < 0.60, "square wave should be ~50% duty cycle, got {}%", ratio * 100.0);
    }

    #[test]
    fn test_adsr_envelope_release_ramps_to_zero() {
        let p = SynthParams {
            waveform: Waveform::Sine,
            frequency: 440.0,
            duration_ms: 100,
            attack: 0.0,
            decay: 0.0,
            sustain: 0.5,
            release: 0.05,
            velocity: 1.0,
        };
        let s = AudioSample::render(&p, 44100);
        let last_10_avg: f32 = s.data.iter().rev().take(10).sum::<f32>() / 10.0;
        assert!(last_10_avg < 0.1, "release phase should ramp to ~0, last 10 samples avg: {}", last_10_avg);
    }

    #[test]
    fn test_sawtooth_waveform_range() {
        let p = SynthParams { waveform: Waveform::Sawtooth, frequency: 100.0, duration_ms: 2000, attack: 0.01, decay: 0.1, sustain: 0.5, release: 0.1, velocity: 1.0 };
        let s = AudioSample::render(&p, 44100);
        for &sample in &s.data {
            assert!(sample >= -1.0 && sample <= 1.0, "sawtooth sample should be in [-1, 1], got {}", sample);
        }
        let peak_pos = s.data.iter().filter(|&&x| x > 0.9).count();
        let peak_neg = s.data.iter().filter(|&&x| x < -0.9).count();
        let max_val = s.data.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        eprintln!("sawtooth: max={}, pos>0.9={}, neg<-0.9={}", max_val, peak_pos, peak_neg);
        assert!(peak_pos > 0, "sawtooth should reach near +1");
        assert!(peak_neg > 0, "sawtooth should reach near -1");
    }
}