use std::f32::consts::{PI, TAU};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{
    PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FILENAME, SND_MEMORY, SND_NODEFAULT,
};

use crate::config::NotifSoundPreset;

const WAV_SAMPLE_RATE: u32 = 44_100;
const SR_F: f32 = WAV_SAMPLE_RATE as f32;
const INV_SR: f32 = 1.0 / SR_F;

// ---------------------------------------------------------------------------
// Deterministic RNG & Biquad DSP core
// ---------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1) ^ 0x9E37_79B9_7F4A_7C15)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// Returns a sample uniformly distributed in `[-1.0, 1.0]`.
    fn next_bipolar(&mut self) -> f32 {
        let u = (self.next_u64() >> 40) as f32 / (1u32 << 24) as f32;
        u * 2.0 - 1.0
    }
}

/// Direct Form II Transposed biquad filter with clamped stability parameters.
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn bandpass_peak(freq: f32, q: f32) -> Self {
        let mut f = Self::identity();
        f.set_bandpass_peak(freq, q);
        f
    }

    fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// Constant 0 dB peak gain bandpass filter.
    fn set_bandpass_peak(&mut self, freq: f32, q: f32) {
        let fc = freq.clamp(20.0, 0.45 * SR_F);
        let qv = q.clamp(0.5, 18.0);
        let w0 = TAU * fc * INV_SR;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * qv);
        let a0_inv = 1.0 / (1.0 + alpha);
        self.b0 = alpha * a0_inv;
        self.b1 = 0.0;
        self.b2 = -alpha * a0_inv;
        self.a1 = (-2.0 * cos_w0) * a0_inv;
        self.a2 = (1.0 - alpha) * a0_inv;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

#[derive(Clone, Copy)]
enum SpaceProfile {
    #[allow(dead_code)]
    Dry,
    IntimateWood,
    ClearAir,
    ForestCanopy,
    SavannaOpen,
    GlacierCave,
}

struct Tap {
    delay_ms: f32,
    gain: f32,
    cross_pan: bool,
}

struct StereoBuf {
    samples: Vec<[f32; 2]>,
}

impl StereoBuf {
    fn new_ms(duration_ms: usize) -> Self {
        let count = (WAV_SAMPLE_RATE as usize * duration_ms) / 1000;
        Self {
            samples: vec![[0.0, 0.0]; count.max(1)],
        }
    }

    /// Mixes a mono buffer into stereo using equal-power panning clamped to `[-0.35, 0.35]`.
    fn mix_mono(&mut self, start_s: f32, pan: f32, mono: &[f32]) {
        let start = (start_s.max(0.0) * SR_F).round() as usize;
        if start >= self.samples.len() {
            return;
        }
        let clamped_pan = pan.clamp(-0.35, 0.35);
        let angle = (clamped_pan + 1.0) * (PI * 0.25);
        let gl = angle.cos();
        let gr = angle.sin();
        let avail = (self.samples.len() - start).min(mono.len());
        for i in 0..avail {
            let s = mono[i];
            self.samples[start + i][0] += s * gl;
            self.samples[start + i][1] += s * gr;
        }
    }

    fn apply_dc_blocker(&mut self) {
        // 1-pole high-pass at ~25 Hz
        let r = (-TAU * 25.0 * INV_SR).exp();
        let mut x1 = [0.0f32; 2];
        let mut y1 = [0.0f32; 2];
        for frame in &mut self.samples {
            for ch in 0..2 {
                let x = frame[ch];
                let y = x - x1[ch] + r * y1[ch];
                x1[ch] = x;
                y1[ch] = y;
                frame[ch] = y;
            }
        }
    }

    fn apply_space(&mut self, profile: SpaceProfile) {
        let (taps, lp_hz): (&[Tap], f32) = match profile {
            SpaceProfile::Dry => return,
            SpaceProfile::IntimateWood => (
                &[
                    Tap { delay_ms: 9.7, gain: 0.14, cross_pan: true },
                    Tap { delay_ms: 17.3, gain: 0.10, cross_pan: false },
                    Tap { delay_ms: 29.1, gain: 0.06, cross_pan: true },
                    Tap { delay_ms: 41.9, gain: 0.04, cross_pan: false },
                ],
                3400.0,
            ),
            SpaceProfile::ClearAir => (
                &[
                    Tap { delay_ms: 13.1, gain: 0.16, cross_pan: true },
                    Tap { delay_ms: 23.7, gain: 0.12, cross_pan: false },
                    Tap { delay_ms: 37.9, gain: 0.08, cross_pan: true },
                    Tap { delay_ms: 53.3, gain: 0.055, cross_pan: false },
                    Tap { delay_ms: 71.1, gain: 0.035, cross_pan: true },
                ],
                5200.0,
            ),
            SpaceProfile::ForestCanopy => (
                &[
                    Tap { delay_ms: 17.9, gain: 0.17, cross_pan: true },
                    Tap { delay_ms: 31.3, gain: 0.13, cross_pan: false },
                    Tap { delay_ms: 47.7, gain: 0.095, cross_pan: true },
                    Tap { delay_ms: 67.3, gain: 0.065, cross_pan: false },
                    Tap { delay_ms: 89.9, gain: 0.045, cross_pan: true },
                ],
                4200.0,
            ),
            SpaceProfile::SavannaOpen => (
                &[
                    Tap { delay_ms: 19.3, gain: 0.14, cross_pan: true },
                    Tap { delay_ms: 37.1, gain: 0.10, cross_pan: false },
                    Tap { delay_ms: 61.7, gain: 0.075, cross_pan: true },
                    Tap { delay_ms: 83.9, gain: 0.05, cross_pan: false },
                ],
                3600.0,
            ),
            SpaceProfile::GlacierCave => (
                &[
                    Tap { delay_ms: 21.1, gain: 0.21, cross_pan: true },
                    Tap { delay_ms: 39.7, gain: 0.17, cross_pan: false },
                    Tap { delay_ms: 61.3, gain: 0.13, cross_pan: true },
                    Tap { delay_ms: 87.7, gain: 0.095, cross_pan: false },
                    Tap { delay_ms: 118.1, gain: 0.065, cross_pan: true },
                    Tap { delay_ms: 149.9, gain: 0.04, cross_pan: false },
                ],
                5600.0,
            ),
        };

        let dry = self.samples.clone();
        let len = dry.len();
        let mut wet = vec![[0.0f32; 2]; len];
        for tap in taps {
            let d = (tap.delay_ms * 0.001 * SR_F).round() as usize;
            if d >= len {
                continue;
            }
            for i in d..len {
                let s = dry[i - d];
                if tap.cross_pan {
                    wet[i][0] += s[1] * tap.gain;
                    wet[i][1] += s[0] * tap.gain;
                } else {
                    wet[i][0] += s[0] * tap.gain;
                    wet[i][1] += s[1] * tap.gain;
                }
            }
        }

        // 1-pole low-pass air absorption on the wet reflection tail.
        let alpha = 1.0 - (-TAU * lp_hz * INV_SR).exp();
        let mut lp_state = [0.0f32; 2];
        for i in 0..len {
            for ch in 0..2 {
                lp_state[ch] += alpha * (wet[i][ch] - lp_state[ch]);
                self.samples[i][ch] = dry[i][ch] + lp_state[ch];
            }
        }
    }

    fn finalize_wav(mut self, space: SpaceProfile, target_peak: f32, target_rms: f32) -> Vec<u8> {
        self.apply_space(space);
        self.apply_dc_blocker();

        let len = self.samples.len();
        let fade_in = ((0.0015 * SR_F).round() as usize).min(len / 4);
        let fade_out = ((0.014 * SR_F).round() as usize).min(len / 3);
        for i in 0..fade_in {
            let g = 0.5 - 0.5 * (PI * i as f32 / fade_in.max(1) as f32).cos();
            self.samples[i][0] *= g;
            self.samples[i][1] *= g;
        }
        for i in 0..fade_out {
            let idx = len - 1 - i;
            let g = 0.5 - 0.5 * (PI * i as f32 / fade_out.max(1) as f32).cos();
            self.samples[idx][0] *= g;
            self.samples[idx][1] *= g;
        }

        let mut peak = 0.0f32;
        for frame in &self.samples {
            peak = peak.max(frame[0].abs()).max(frame[1].abs());
        }
        if peak > 1e-6 {
            let thresh = peak * 0.05;
            let mut sum_sq = 0.0f64;
            let mut active = 0usize;
            for frame in &self.samples {
                for ch in 0..2 {
                    let v = frame[ch];
                    if v.abs() >= thresh {
                        sum_sq += (v as f64) * (v as f64);
                        active += 1;
                    }
                }
            }
            let rms = if active > 0 {
                (sum_sq / active as f64).sqrt() as f32
            } else {
                0.0
            };
            let gain_rms = if rms > 1e-6 {
                target_rms / rms
            } else {
                1.0
            };
            let gain_peak = target_peak / peak;
            let gain = gain_rms.min(gain_peak);
            for frame in &mut self.samples {
                for ch in 0..2 {
                    let v = frame[ch] * gain;
                    // Smooth tanh knee only above 0.85 to preserve transient linearity.
                    frame[ch] = if v.abs() > 0.85 {
                        v.signum() * (0.85 + 0.15 * ((v.abs() - 0.85) / 0.15).tanh())
                    } else {
                        v
                    };
                }
            }
        }

        encode_pcm16_stereo_wav(WAV_SAMPLE_RATE, &self.samples)
    }
}

fn encode_pcm16_stereo_wav(sample_rate: u32, samples: &[[f32; 2]]) -> Vec<u8> {
    let data_bytes = (samples.len() * 4) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&2u16.to_le_bytes()); // stereo
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 4).to_le_bytes()); // byte rate
    wav.extend_from_slice(&4u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for frame in samples {
        for &s in frame {
            let pcm = (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            wav.extend_from_slice(&pcm.to_le_bytes());
        }
    }
    wav
}

// ---------------------------------------------------------------------------
// Phase-continuous physical & bio-acoustic synthesizers
// ---------------------------------------------------------------------------

/// Physical Minnaert rising-bubble water droplet with optional meniscus splash transient.
fn render_minnaert_drop(
    duration_s: f32,
    f0: f32,
    rise_ratio: f32,
    tau_f: f32,
    tau_amp: f32,
    attack_s: f32,
    splash_amp: f32,
    seed: u64,
) -> Vec<f32> {
    let n = (duration_s * SR_F).round() as usize;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    let mut rng = Rng::new(seed);
    let mut splash_bp = Biquad::bandpass_peak((f0 * 3.1).clamp(1600.0, 5200.0), 2.4);
    let att = attack_s.max(0.0005);
    let tf = tau_f.max(0.004);
    let ta = tau_amp.max(0.006);

    for i in 0..n {
        let t = i as f32 * INV_SR;
        let inst_freq = f0 * (1.0 + (rise_ratio - 1.0) * (1.0 - (-t / tf).exp()));
        phase += TAU * inst_freq * INV_SR;
        if phase >= TAU {
            phase -= TAU;
        }
        let env = (1.0 - (-t / att).exp()) * (-t / ta).exp();
        let body = (phase.sin() + 0.14 * (2.0 * phase).sin() * (-t / (ta * 0.55)).exp()) * env;

        let splash = if t < 0.0045 && splash_amp > 0.0 {
            let s_env = (t / 0.0004).min(1.0) * (-t * 1100.0).exp();
            splash_bp.process(rng.next_bipolar()) * s_env * splash_amp
        } else {
            0.0
        };
        out.push(body + splash);
    }
    out
}

/// Multi-partial modal strike synthesizer for stone, wood, marimba, crystal, and wind chimes.
#[allow(clippy::too_many_arguments)]
fn render_modal_strike(
    duration_s: f32,
    base_freq: f32,
    partials: &[(f32, f32, f32)],
    attack_s: f32,
    detune_hz: f32,
    transient_amp: f32,
    transient_hz: f32,
    transient_decay: f32,
    seed: u64,
) -> Vec<f32> {
    let n = (duration_s * SR_F).round() as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = Rng::new(seed);
    let mut bp = Biquad::bandpass_peak(transient_hz, 2.2);
    let att = attack_s.max(0.0006);

    for i in 0..n {
        let t = i as f32 * INV_SR;
        let att_env = if t < att {
            0.5 - 0.5 * (PI * t / att).cos()
        } else {
            1.0
        };
        let mut sum = 0.0f32;
        for &(ratio, amp, decay) in partials {
            let f = base_freq * ratio;
            if f >= 0.45 * SR_F {
                continue;
            }
            let e = (-t * decay).exp();
            if detune_hz.abs() > 1e-4 {
                let s1 = (TAU * (f - detune_hz * 0.5) * t).sin();
                let s2 = (TAU * (f + detune_hz * 0.5) * t).sin();
                sum += 0.5 * (s1 + s2) * amp * e;
            } else {
                sum += (TAU * f * t).sin() * amp * e;
            }
        }
        let click = if t < 0.015 && transient_amp > 0.0 {
            let c_env = (-t * transient_decay).exp();
            bp.process(rng.next_bipolar()) * c_env * transient_amp
        } else {
            0.0
        };
        out[i] = sum * att_env + click;
    }
    out
}

/// Phase-continuous songbird syrinx / soaring whistle voice.
#[allow(clippy::too_many_arguments)]
fn render_syrinx_phrase(
    duration_s: f32,
    mut freq_fn: impl FnMut(f32) -> f32,
    mut amp_fn: impl FnMut(f32) -> f32,
    h2: f32,
    h3: f32,
    vib_hz: f32,
    vib_depth: f32,
    breath_amp: f32,
    formant: Option<(f32, f32)>,
    seed: u64,
) -> Vec<f32> {
    let n = (duration_s * SR_F).round() as usize;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    let mut rng = Rng::new(seed);
    let mut bp = formant.map(|(fc, q)| Biquad::bandpass_peak(fc, q));
    let mut breath_bp = Biquad::bandpass_peak(2400.0, 1.8);
    let dur = duration_s.max(0.005);

    for i in 0..n {
        let t = i as f32 * INV_SR;
        let u = (t / dur).clamp(0.0, 1.0);
        let vib = if vib_depth > 0.0 {
            1.0 + vib_depth * (TAU * vib_hz * t).sin()
        } else {
            1.0
        };
        let f = (freq_fn(u) * vib).clamp(80.0, 0.42 * SR_F);
        phase += TAU * f * INV_SR;
        if phase >= TAU {
            phase -= TAU;
        }
        let env = amp_fn(u).max(0.0);
        let mut sig = phase.sin();
        if h2 != 0.0 {
            sig += h2 * (2.0 * phase).sin();
        }
        if h3 != 0.0 {
            sig += h3 * (3.0 * phase).sin();
        }
        if breath_amp > 0.0 {
            let n_s = rng.next_bipolar();
            breath_bp.set_bandpass_peak((f * 1.15).clamp(700.0, 7500.0), 2.5);
            sig += breath_bp.process(n_s) * breath_amp;
        }
        if let Some(filter) = bp.as_mut() {
            sig = filter.process(sig);
        }
        out.push(sig * env);
    }
    out
}

/// Bandlimited harmonic glottal source shaped by 1–2 time-varying vocal-tract formants.
#[allow(clippy::too_many_arguments)]
fn render_formant_call(
    duration_s: f32,
    mut f0_fn: impl FnMut(f32) -> f32,
    mut f1_fn: impl FnMut(f32) -> f32,
    q1: f32,
    f2_spec: Option<(f32, f32, f32)>, // (start_hz, end_hz, gain)
    q2: f32,
    mut amp_fn: impl FnMut(f32) -> f32,
    max_harmonics: usize,
) -> Vec<f32> {
    let n = (duration_s * SR_F).round() as usize;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    let mut bp1 = Biquad::bandpass_peak(1200.0, q1);
    let mut bp2 = Biquad::bandpass_peak(2400.0, q2);
    let dur = duration_s.max(0.005);
    let harms = max_harmonics.clamp(1, 9);

    for i in 0..n {
        let t = i as f32 * INV_SR;
        let u = (t / dur).clamp(0.0, 1.0);
        let f0 = f0_fn(u).clamp(60.0, 0.35 * SR_F);
        phase += TAU * f0 * INV_SR;
        if phase >= TAU {
            phase -= TAU;
        }
        let mut glottal = 0.0f32;
        for h in 1..=harms {
            if f0 * h as f32 >= 0.44 * SR_F {
                break;
            }
            let w = 1.0 / (h as f32).powf(0.9);
            glottal += (h as f32 * phase).sin() * w;
        }
        let f1 = f1_fn(u);
        bp1.set_bandpass_peak(f1, q1);
        let mut y = bp1.process(glottal);
        if let Some((s_hz, e_hz, g2)) = f2_spec {
            let f2 = s_hz + (e_hz - s_hz) * u;
            bp2.set_bandpass_peak(f2, q2);
            y += bp2.process(glottal) * g2;
        }
        out.push(y * amp_fn(u).max(0.0));
    }
    out
}

/// High-Q bandpassed stridulation pulse train for gentle evening/grassland crickets.
fn render_cricket_pulses(
    carrier_hz: f32,
    pulse_count: usize,
    pulse_ms: f32,
    gap_ms: f32,
    seed: u64,
) -> Vec<f32> {
    let pulse_s = pulse_ms * 0.001;
    let step_s = (pulse_ms + gap_ms) * 0.001;
    let total_s = pulse_count as f32 * step_s + 0.025;
    let n = (total_s * SR_F).round() as usize;
    let mut out = vec![0.0f32; n];
    let mut bp = Biquad::bandpass_peak(carrier_hz, 8.5);
    let mut rng = Rng::new(seed);
    let mut phase = 0.0f32;

    for i in 0..n {
        let t = i as f32 * INV_SR;
        let p_idx = (t / step_s).floor() as usize;
        if p_idx >= pulse_count {
            continue;
        }
        let local_t = t - p_idx as f32 * step_s;
        if local_t >= pulse_s {
            continue;
        }
        let u = (local_t / pulse_s).clamp(0.0, 1.0);
        let pulse_env = (PI * u).sin().powf(1.3);
        let global_env = if p_idx == 0 {
            0.78
        } else if p_idx + 1 == pulse_count {
            0.72
        } else {
            1.0
        };
        phase += TAU * (carrier_hz + 45.0 * (u - 0.5)) * INV_SR;
        if phase >= TAU {
            phase -= TAU;
        }
        let excited = 0.65 * phase.sin() + 0.35 * rng.next_bipolar();
        out[i] = bp.process(excited) * pulse_env * global_env;
    }
    out
}

#[inline]
fn raised_bell(u: f32, rise_end: f32, power: f32) -> f32 {
    if u <= 0.0 || u >= 1.0 {
        return 0.0;
    }
    let re = rise_end.clamp(0.05, 0.9);
    if u < re {
        (0.5 - 0.5 * (PI * u / re).cos()).powf(power)
    } else {
        let d = (u - re) / (1.0 - re);
        (0.5 + 0.5 * (PI * d).cos()).powf(power)
    }
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// 11 MIUI-inspired default & dynamic animal notification sound pools
// ---------------------------------------------------------------------------

/// 1. SoftChime (MIUI FadeIn-inspired raised-cosine warm celesta chimes, 4 variants)
fn build_soft_chime_pool() -> Vec<Vec<u8>> {
    let chords: &[(&[f32], f32, f32)] = &[
        (&[1046.50, 1567.98], 0.068, 300.0),          // C6 -> G6
        (&[1174.66, 1760.00], 0.066, 300.0),          // D6 -> A6
        (&[932.33, 1396.91], 0.072, 310.0),           // Bb5 -> F6
        (&[1046.50, 1318.51, 1567.98], 0.056, 360.0), // C6 -> E6 -> G6
    ];
    chords
        .iter()
        .enumerate()
        .map(|(vi, &(notes, gap, dur_ms))| {
            let mut buf = StereoBuf::new_ms(dur_ms as usize);
            for (ni, &freq) in notes.iter().enumerate() {
                let amp_scale = if ni + 1 == notes.len() { 0.88 } else { 1.0 };
                let voice = render_syrinx_phrase(
                    0.22,
                    |_| freq,
                    |u| raised_bell(u, 0.22, 1.15) * amp_scale,
                    0.16,
                    0.04,
                    0.0,
                    0.0,
                    0.0,
                    None,
                    0x100 + vi as u64 * 17 + ni as u64,
                );
                let pan = (ni as f32 - (notes.len() as f32 - 1.0) * 0.5) * 0.14;
                buf.mix_mono(ni as f32 * gap, pan, &voice);
            }
            buf.finalize_wav(SpaceProfile::ClearAir, 0.36, 0.088)
        })
        .collect()
}

/// 2. WaterDrop (MIUI signature dynamic Droplets, 6 pentatonic Minnaert bubbles)
fn build_water_drop_pool() -> Vec<Vec<u8>> {
    // (f0, rise_ratio, tau_f, tau_amp, has_rebound, pan)
    let drops: &[(f32, f32, f32, f32, bool, f32)] = &[
        (587.33, 1.72, 0.036, 0.052, true, -0.06),
        (659.25, 1.66, 0.034, 0.048, false, 0.05),
        (739.99, 1.62, 0.032, 0.045, true, -0.04),
        (783.99, 1.58, 0.030, 0.044, false, 0.08),
        (554.37, 1.80, 0.038, 0.056, true, -0.08),
        (880.00, 1.52, 0.028, 0.040, true, 0.04),
    ];
    drops
        .iter()
        .enumerate()
        .map(|(vi, &(f0, ratio, tf, ta, rebound, pan))| {
            let mut buf = StereoBuf::new_ms(if rebound { 260 } else { 210 });
            let main = render_minnaert_drop(0.16, f0, ratio, tf, ta, 0.0018, 0.18, 0x200 + vi as u64);
            buf.mix_mono(0.008, pan, &main);
            if rebound {
                let mini = render_minnaert_drop(
                    0.09,
                    f0 * 1.48,
                    1.38,
                    0.018,
                    0.024,
                    0.0012,
                    0.08,
                    0x250 + vi as u64,
                );
                let scaled: Vec<f32> = mini.into_iter().map(|s| s * 0.34).collect();
                buf.mix_mono(0.082, -pan * 1.4, &scaled);
            }
            buf.finalize_wav(SpaceProfile::ClearAir, 0.40, 0.092)
        })
        .collect()
}

/// 3. Crystal (MIUI Crystal, sparkling glass inharmonic modal partials, 4 variants)
fn build_crystal_pool() -> Vec<Vec<u8>> {
    let partials: &[(f32, f32, f32)] = &[
        (1.0, 1.0, 13.5),
        (2.756, 0.24, 24.0),
        (5.404, 0.07, 46.0),
    ];
    let patterns: &[(&[f32], f32)] = &[
        (&[1318.51, 1975.53], 0.052), // E6 -> B6
        (&[1396.91, 2093.00], 0.050), // F6 -> C7
        (&[1567.98, 2349.32], 0.048), // G6 -> D7
        (&[1174.66, 1760.00, 2349.32], 0.046),
    ];
    patterns
        .iter()
        .enumerate()
        .map(|(vi, &(notes, gap))| {
            let mut buf = StereoBuf::new_ms(340);
            for (ni, &freq) in notes.iter().enumerate() {
                let s = render_modal_strike(
                    0.26,
                    freq,
                    partials,
                    0.0018,
                    0.9,
                    0.16,
                    (freq * 2.1).min(6800.0),
                    420.0,
                    0x300 + vi as u64 * 13 + ni as u64,
                );
                let g = if ni == 0 { 1.0 } else { 0.68 };
                let scaled: Vec<f32> = s.into_iter().map(|v| v * g).collect();
                let pan = (ni as f32 - (notes.len() as f32 - 1.0) * 0.5) * 0.16;
                buf.mix_mono(ni as f32 * gap, pan, &scaled);
            }
            buf.finalize_wav(SpaceProfile::ClearAir, 0.36, 0.082)
        })
        .collect()
}

/// 4. Pebble (MIUI Pebble, short organic river-stone / wood clack, 4 variants)
fn build_pebble_pool() -> Vec<Vec<u8>> {
    let partials: &[(f32, f32, f32)] = &[
        (1.0, 1.0, 62.0),
        (2.38, 0.42, 95.0),
        (3.85, 0.18, 145.0),
    ];
    let pairs: &[(f32, f32, f32)] = &[
        (520.0, 740.0, 0.046),
        (460.0, 670.0, 0.052),
        (590.0, 820.0, 0.044),
        (490.0, 620.0, 0.058),
    ];
    pairs
        .iter()
        .enumerate()
        .map(|(vi, &(f1, f2, gap))| {
            let mut buf = StereoBuf::new_ms(190);
            let s1 = render_modal_strike(
                0.085,
                f1,
                partials,
                0.001,
                0.0,
                0.42,
                f1 * 3.6,
                340.0,
                0x400 + vi as u64,
            );
            let s2 = render_modal_strike(
                0.075,
                f2,
                partials,
                0.001,
                0.0,
                0.30,
                f2 * 3.5,
                380.0,
                0x440 + vi as u64,
            );
            let s2_scaled: Vec<f32> = s2.into_iter().map(|v| v * 0.62).collect();
            buf.mix_mono(0.006, -0.09, &s1);
            buf.mix_mono(0.006 + gap, 0.11, &s2_scaled);
            buf.finalize_wav(SpaceProfile::IntimateWood, 0.42, 0.092)
        })
        .collect()
}

/// 5. Marimba (Arch-cut rosewood marimba with wool-mallet transient, 4 variants)
fn build_marimba_pool() -> Vec<Vec<u8>> {
    let partials: &[(f32, f32, f32)] = &[
        (1.0, 1.0, 21.0),
        (4.0, 0.24, 72.0),
        (9.8, 0.06, 130.0),
    ];
    let intervals: &[(f32, f32)] = &[
        (698.46, 1046.50), // F5 -> C6
        (783.99, 1174.66), // G5 -> D6
        (587.33, 880.00),  // D5 -> A5
        (659.25, 987.77),  // E5 -> B5
    ];
    intervals
        .iter()
        .enumerate()
        .map(|(vi, &(f1, f2))| {
            let mut buf = StereoBuf::new_ms(300);
            let n1 = render_modal_strike(
                0.22,
                f1,
                partials,
                0.0022,
                0.0,
                0.26,
                f1 * 1.9,
                290.0,
                0x500 + vi as u64,
            );
            let n2 = render_modal_strike(
                0.22,
                f2,
                partials,
                0.0022,
                0.0,
                0.22,
                f2 * 1.85,
                310.0,
                0x550 + vi as u64,
            );
            let n2_scaled: Vec<f32> = n2.into_iter().map(|v| v * 0.86).collect();
            buf.mix_mono(0.005, -0.10, &n1);
            buf.mix_mono(0.078, 0.12, &n2_scaled);
            buf.finalize_wav(SpaceProfile::IntimateWood, 0.40, 0.098)
        })
        .collect()
}

/// 6. DoubleBell (Tubular brass/aluminum wind chimes with gentle beating, 4 variants)
fn build_double_bell_pool() -> Vec<Vec<u8>> {
    let partials: &[(f32, f32, f32)] = &[
        (1.0, 1.0, 15.0),
        (2.76, 0.30, 26.0),
        (5.40, 0.10, 48.0),
    ];
    let pairs: &[(&[f32], f32)] = &[
        (&[783.99, 1174.66], 0.074),          // G5 -> D6
        (&[880.00, 1318.51], 0.070),          // A5 -> E6
        (&[987.77, 1479.98], 0.068),          // B5 -> F#6
        (&[783.99, 987.77, 1567.98], 0.056),  // G5 -> B5 -> G6
    ];
    pairs
        .iter()
        .enumerate()
        .map(|(vi, &(notes, gap))| {
            let mut buf = StereoBuf::new_ms(380);
            for (ni, &freq) in notes.iter().enumerate() {
                let s = render_modal_strike(
                    0.29,
                    freq,
                    partials,
                    0.0025,
                    1.8,
                    0.18,
                    (freq * 2.4).min(6400.0),
                    360.0,
                    0x600 + vi as u64 * 11 + ni as u64,
                );
                let g = 0.78 + ni as f32 * 0.08;
                let scaled: Vec<f32> = s.into_iter().map(|v| v * g).collect();
                let pan = (ni as f32 - (notes.len() as f32 - 1.0) * 0.5) * 0.18;
                buf.mix_mono(ni as f32 * gap, pan, &scaled);
            }
            buf.finalize_wav(SpaceProfile::ClearAir, 0.38, 0.090)
        })
        .collect()
}

/// 7. NatureBirds (MIUI 11 「宿鸟流萤」, 6 woodland birds & evening cricket calls)
fn build_nature_birds_pool() -> Vec<Vec<u8>> {
    let mut pool = Vec::with_capacity(6);

    // (0) Great Tit (山雀清啭): bright two-syllable "tee-chü"
    {
        let mut buf = StereoBuf::new_ms(320);
        let c1 = render_syrinx_phrase(
            0.095,
            |u| lerp(3450.0, 3920.0, u.powf(0.75)),
            |u| raised_bell(u, 0.28, 1.2),
            0.12,
            0.0,
            24.0,
            0.006,
            0.06,
            None,
            0x701,
        );
        let c2 = render_syrinx_phrase(
            0.115,
            |u| lerp(2980.0, 2240.0, u.powf(0.85)),
            |u| raised_bell(u, 0.22, 1.15),
            0.15,
            0.0,
            18.0,
            0.005,
            0.07,
            None,
            0x702,
        );
        buf.mix_mono(0.012, -0.14, &c1);
        buf.mix_mono(0.132, 0.10, &c2);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.35, 0.082));
    }

    // (1) Thrush (画眉婉转): liquid rising flute phrase
    {
        let mut buf = StereoBuf::new_ms(380);
        let c1 = render_syrinx_phrase(
            0.125,
            |u| 1620.0 + 780.0 * u + 190.0 * (PI * u).sin(),
            |u| raised_bell(u, 0.30, 1.25),
            0.18,
            0.05,
            14.0,
            0.010,
            0.08,
            None,
            0x711,
        );
        let c2 = render_syrinx_phrase(
            0.150,
            |u| 2150.0 + 920.0 * (u * PI * 0.85).sin() - 180.0 * u,
            |u| raised_bell(u, 0.24, 1.20),
            0.15,
            0.04,
            16.0,
            0.012,
            0.07,
            None,
            0x712,
        );
        buf.mix_mono(0.010, -0.10, &c1);
        buf.mix_mono(0.148, 0.12, &c2);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.36, 0.086));
    }

    // (2) Willow Warbler (柳莺双啼): cascading delicate triple warble
    {
        let mut buf = StereoBuf::new_ms(360);
        let notes = [(2950.0, 2320.0, 0.078), (2620.0, 1980.0, 0.082), (2260.0, 1680.0, 0.095)];
        let mut t_start = 0.012f32;
        for (i, &(f_a, f_b, d)) in notes.iter().enumerate() {
            let v = render_syrinx_phrase(
                d,
                |u| lerp(f_a, f_b, u) + 120.0 * (TAU * 2.0 * u).sin() * (1.0 - u),
                |u| raised_bell(u, 0.24, 1.15) * (1.0 - i as f32 * 0.12),
                0.10,
                0.0,
                0.0,
                0.0,
                0.05,
                None,
                0x721 + i as u64,
            );
            buf.mix_mono(t_start, (i as f32 - 1.0) * 0.12, &v);
            t_start += d + 0.022;
        }
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.35, 0.082));
    }

    // (3) Bluebird (蓝鸲柔鸣): mellow warm arch call
    {
        let mut buf = StereoBuf::new_ms(340);
        let call = render_syrinx_phrase(
            0.220,
            |u| 1320.0 + 540.0 * (PI * u).sin() + 140.0 * (TAU * 2.2 * u).sin(),
            |u| raised_bell(u, 0.34, 1.25),
            0.22,
            0.05,
            11.0,
            0.010,
            0.10,
            Some((1750.0, 2.2)),
            0x731,
        );
        buf.mix_mono(0.015, 0.04, &call);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.38, 0.090));
    }

    // (4) Summer Cricket (夏夜蟋蟀微鸣): silky 3-pulse evening stridulation
    {
        let mut buf = StereoBuf::new_ms(330);
        let chirp = render_cricket_pulses(4150.0, 3, 44.0, 34.0, 0x741);
        buf.mix_mono(0.016, 0.16, &chirp);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.34, 0.075));
    }

    // (5) Morning Robin & Dewdrop (晨露知更鸟)
    {
        let mut buf = StereoBuf::new_ms(390);
        let c1 = render_syrinx_phrase(
            0.090,
            |u| lerp(2480.0, 3260.0, u.powf(0.8)),
            |u| raised_bell(u, 0.28, 1.2),
            0.14,
            0.0,
            18.0,
            0.008,
            0.06,
            None,
            0x751,
        );
        let c2 = render_syrinx_phrase(
            0.105,
            |u| lerp(3100.0, 2560.0, u) + 210.0 * (PI * u).sin(),
            |u| raised_bell(u, 0.25, 1.15) * 0.88,
            0.14,
            0.0,
            15.0,
            0.008,
            0.06,
            None,
            0x752,
        );
        let dew = render_minnaert_drop(0.11, 784.0, 1.54, 0.028, 0.036, 0.0014, 0.12, 0x753);
        let dew_soft: Vec<f32> = dew.into_iter().map(|s| s * 0.45).collect();
        buf.mix_mono(0.010, -0.15, &c1);
        buf.mix_mono(0.112, 0.08, &c2);
        buf.mix_mono(0.220, 0.20, &dew_soft);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.36, 0.084));
    }

    pool
}

/// 8. AnimalRainforest (MIUI 12.5 亚马逊雨林, 6 rainforest species)
fn build_animal_rainforest_pool() -> Vec<Vec<u8>> {
    let mut pool = Vec::with_capacity(6);

    // (0) Coquí tree frog (波多黎各树蛙): iconic "co-quí!" formant call
    {
        let mut buf = StereoBuf::new_ms(390);
        let co = render_formant_call(
            0.088,
            |u| lerp(1120.0, 1185.0, u),
            |u| lerp(1180.0, 1280.0, u),
            6.2,
            None,
            4.0,
            |u| raised_bell(u, 0.20, 1.1),
            3,
        );
        let qui = render_formant_call(
            0.128,
            |u| lerp(1580.0, 2420.0, u.powf(0.72)),
            |u| lerp(1680.0, 2520.0, u.powf(0.72)),
            5.8,
            Some((3100.0, 3800.0, 0.22)),
            5.0,
            |u| raised_bell(u, 0.22, 1.15) * 1.15,
            3,
        );
        buf.mix_mono(0.014, -0.12, &co);
        buf.mix_mono(0.152, 0.10, &qui);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.38, 0.090));
    }

    // (1) Tropical Parakeet (热带绿鹦鹉): bright rising triple staccato chirp
    {
        let mut buf = StereoBuf::new_ms(340);
        let chirps = [(1480.0, 2260.0, 0.056), (1680.0, 2540.0, 0.056), (1860.0, 2860.0, 0.072)];
        let mut t0 = 0.010f32;
        for (i, &(f_a, f_b, d)) in chirps.iter().enumerate() {
            let c = render_formant_call(
                d,
                |u| lerp(f_a, f_b, u.powf(0.68)),
                |u| lerp(f_a * 1.25, f_b * 1.18, u),
                3.6,
                Some((3200.0, 3900.0, 0.35)),
                3.2,
                |u| raised_bell(u, 0.22, 1.05) * (0.88 + 0.08 * i as f32),
                5,
            );
            buf.mix_mono(t0, (i as f32 - 1.0) * 0.14, &c);
            t0 += d + 0.028;
        }
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.37, 0.088));
    }

    // (2) Toucan beak knock & Bellbird (巨嘴鸟木喙清叩与雨林钟雀)
    {
        let mut buf = StereoBuf::new_ms(410);
        let knock_partials: &[(f32, f32, f32)] = &[
            (1.0, 1.0, 56.0),
            (2.12, 0.48, 86.0),
            (3.45, 0.22, 130.0),
        ];
        let k1 = render_modal_strike(0.08, 410.0, knock_partials, 0.001, 0.0, 0.42, 1450.0, 320.0, 0x821);
        let k2 = render_modal_strike(0.08, 465.0, knock_partials, 0.001, 0.0, 0.36, 1620.0, 340.0, 0x822);
        let bell = render_syrinx_phrase(
            0.195,
            |u| lerp(2480.0, 2390.0, u),
            |u| raised_bell(u, 0.16, 1.1),
            0.22,
            0.06,
            6.5,
            0.004,
            0.04,
            Some((2450.0, 5.2)),
            0x823,
        );
        let bell_soft: Vec<f32> = bell.into_iter().map(|s| s * 0.76).collect();
        buf.mix_mono(0.008, -0.18, &k1);
        buf.mix_mono(0.072, -0.12, &k2);
        buf.mix_mono(0.145, 0.18, &bell_soft);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.39, 0.090));
    }

    // (3) Red-eyed Tree Frog (红眼树蛙轻嘀): bouncy vocal-sac "brip-brip"
    {
        let mut buf = StereoBuf::new_ms(300);
        for i in 0..2 {
            let f0_start = if i == 0 { 460.0 } else { 520.0 };
            let f0_end = if i == 0 { 980.0 } else { 1120.0 };
            let brip = render_formant_call(
                0.064,
                |u| lerp(f0_start, f0_end, u.powf(0.62)),
                |u| lerp(920.0, 1780.0, u.powf(0.75)),
                4.2,
                Some((2100.0, 2750.0, 0.28)),
                4.0,
                |u| raised_bell(u, 0.24, 1.15) * if i == 0 { 0.92 } else { 1.0 },
                5,
            );
            buf.mix_mono(0.012 + i as f32 * 0.105, if i == 0 { -0.14 } else { 0.14 }, &brip);
        }
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.38, 0.090));
    }

    // (4) Amazon Songbird (亚马逊鸣禽): sparkling downward-upward trill
    {
        let mut buf = StereoBuf::new_ms(360);
        let c1 = render_syrinx_phrase(
            0.115,
            |u| 3480.0 - 980.0 * u + 220.0 * (TAU * 3.0 * u).sin(),
            |u| raised_bell(u, 0.24, 1.15),
            0.12,
            0.0,
            26.0,
            0.012,
            0.05,
            None,
            0x841,
        );
        let c2 = render_syrinx_phrase(
            0.130,
            |u| 2560.0 + 1140.0 * u.powf(0.78) + 160.0 * (TAU * 2.0 * u).sin(),
            |u| raised_bell(u, 0.26, 1.15),
            0.12,
            0.0,
            22.0,
            0.010,
            0.05,
            None,
            0x842,
        );
        buf.mix_mono(0.010, 0.12, &c1);
        buf.mix_mono(0.138, -0.12, &c2);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.35, 0.082));
    }

    // (5) Canopy drop & distant tree frog (雨林水珠与树蛙呼应)
    {
        let mut buf = StereoBuf::new_ms(400);
        let drop = render_minnaert_drop(0.14, 620.0, 1.72, 0.032, 0.044, 0.0015, 0.16, 0x851);
        let frog = render_formant_call(
            0.112,
            |u| lerp(1640.0, 2320.0, u.powf(0.7)),
            |u| lerp(1760.0, 2450.0, u.powf(0.7)),
            6.0,
            None,
            4.5,
            |u| raised_bell(u, 0.22, 1.2) * 0.62,
            3,
        );
        buf.mix_mono(0.008, -0.16, &drop);
        buf.mix_mono(0.155, 0.20, &frog);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.38, 0.088));
    }

    pool
}

/// 9. AnimalSavanna (MIUI 12.5 非洲草原, 5 savanna species)
fn build_animal_savanna_pool() -> Vec<Vec<u8>> {
    let mut pool = Vec::with_capacity(5);

    // (0) Meerkat chirp (狐獴可爱上升啾鸣): two-beat rising nasal chirp
    {
        let mut buf = StereoBuf::new_ms(320);
        for i in 0..2 {
            let f_lo = if i == 0 { 680.0 } else { 780.0 };
            let f_hi = if i == 0 { 1320.0 } else { 1560.0 };
            let c = render_formant_call(
                0.082,
                |u| lerp(f_lo, f_hi, u.powf(0.68)),
                |u| lerp(1420.0, 2240.0, u),
                3.8,
                Some((2600.0, 3200.0, 0.30)),
                3.5,
                |u| raised_bell(u, 0.24, 1.1) * if i == 0 { 0.88 } else { 1.0 },
                6,
            );
            buf.mix_mono(0.012 + i as f32 * 0.112, if i == 0 { -0.10 } else { 0.10 }, &c);
        }
        pool.push(buf.finalize_wav(SpaceProfile::SavannaOpen, 0.38, 0.090));
    }

    // (1) African Weaver Bird (非洲织布鸟): crisp rhythmic double-whistle
    {
        let mut buf = StereoBuf::new_ms(330);
        let c1 = render_syrinx_phrase(
            0.095,
            |u| 1760.0 + 780.0 * (PI * u).sin(),
            |u| raised_bell(u, 0.25, 1.15),
            0.16,
            0.04,
            16.0,
            0.008,
            0.09,
            None,
            0x911,
        );
        let c2 = render_syrinx_phrase(
            0.115,
            |u| lerp(2620.0, 1840.0, u.powf(0.85)),
            |u| raised_bell(u, 0.22, 1.15),
            0.18,
            0.04,
            14.0,
            0.007,
            0.09,
            None,
            0x912,
        );
        buf.mix_mono(0.012, -0.14, &c1);
        buf.mix_mono(0.125, 0.14, &c2);
        pool.push(buf.finalize_wav(SpaceProfile::SavannaOpen, 0.36, 0.086));
    }

    // (2) Savanna Bellbird Duet (草原铃鸟二重鸣): hollow bell-flute + fifth-below answer
    {
        let mut buf = StereoBuf::new_ms(390);
        let lead = render_syrinx_phrase(
            0.128,
            |u| lerp(1567.98, 1525.0, u),
            |u| raised_bell(u, 0.14, 1.15),
            0.14,
            0.03,
            0.0,
            0.0,
            0.04,
            Some((1560.0, 4.8)),
            0x921,
        );
        let answer = render_syrinx_phrase(
            0.148,
            |u| lerp(1046.50, 1020.0, u),
            |u| raised_bell(u, 0.16, 1.15) * 0.90,
            0.16,
            0.04,
            0.0,
            0.0,
            0.04,
            Some((1050.0, 4.2)),
            0x922,
        );
        buf.mix_mono(0.012, -0.22, &lead);
        buf.mix_mono(0.155, 0.22, &answer);
        pool.push(buf.finalize_wav(SpaceProfile::SavannaOpen, 0.38, 0.094));
    }

    // (3) Savanna Dove (草原斑鸠): warm hollow resonant coo cadence
    {
        let mut buf = StereoBuf::new_ms(430);
        let coo1 = render_formant_call(
            0.135,
            |u| 485.0 + 42.0 * (PI * u).sin(),
            |u| 510.0 + 35.0 * (PI * u).sin(),
            3.8,
            Some((960.0, 1020.0, 0.16)),
            3.2,
            |u| raised_bell(u, 0.32, 1.2),
            3,
        );
        let coo2 = render_formant_call(
            0.175,
            |u| lerp(515.0, 445.0, u.powf(0.85)),
            |u| lerp(535.0, 465.0, u.powf(0.85)),
            4.0,
            Some((980.0, 880.0, 0.14)),
            3.2,
            |u| raised_bell(u, 0.28, 1.2) * 0.92,
            3,
        );
        buf.mix_mono(0.015, -0.06, &coo1);
        buf.mix_mono(0.168, 0.08, &coo2);
        pool.push(buf.finalize_wav(SpaceProfile::SavannaOpen, 0.40, 0.102));
    }

    // (4) Sunbird & Grassland Cricket (太阳鸟与草原鸣虫)
    {
        let mut buf = StereoBuf::new_ms(390);
        let flick = render_syrinx_phrase(
            0.092,
            |u| lerp(2420.0, 3680.0, u.powf(0.65)),
            |u| raised_bell(u, 0.25, 1.15),
            0.10,
            0.0,
            20.0,
            0.008,
            0.06,
            None,
            0x941,
        );
        let crick = render_cricket_pulses(3920.0, 3, 38.0, 30.0, 0x942);
        let crick_soft: Vec<f32> = crick.into_iter().map(|s| s * 0.56).collect();
        buf.mix_mono(0.010, -0.16, &flick);
        buf.mix_mono(0.115, 0.18, &crick_soft);
        pool.push(buf.finalize_wav(SpaceProfile::SavannaOpen, 0.36, 0.084));
    }

    pool
}

/// 10. AnimalAustralia (MIUI 12.5 澳洲丛林, 5 Australian bush species)
fn build_animal_australia_pool() -> Vec<Vec<u8>> {
    let mut pool = Vec::with_capacity(5);

    // (0) Bell Miner (钟矿鸟标志性 "叮!"): crystalline bird ping + distant answer
    {
        let mut buf = StereoBuf::new_ms(390);
        let ping1 = render_syrinx_phrase(
            0.145,
            |u| lerp(3180.0, 3140.0, u),
            |u| raised_bell(u, 0.12, 1.12),
            0.10,
            0.0,
            0.0,
            0.0,
            0.03,
            Some((3160.0, 6.0)),
            0xA01,
        );
        let ping2 = render_syrinx_phrase(
            0.155,
            |u| lerp(2790.0, 2760.0, u),
            |u| raised_bell(u, 0.14, 1.15) * 0.52,
            0.08,
            0.0,
            0.0,
            0.0,
            0.04,
            Some((2780.0, 5.5)),
            0xA02,
        );
        buf.mix_mono(0.010, -0.18, &ping1);
        buf.mix_mono(0.168, 0.24, &ping2);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.36, 0.084));
    }

    // (1) Kookaburra chuckle (笑翠鸟轻快四拍短笑): playful gentle 4-syllable laugh
    {
        let mut buf = StereoBuf::new_ms(430);
        let notes = [(640.0, 820.0), (700.0, 910.0), (760.0, 980.0), (620.0, 760.0)];
        for (i, &(fa, fb)) in notes.iter().enumerate() {
            let ha = render_formant_call(
                0.068,
                |u| fa + (fb - fa) * (PI * u).sin(),
                |u| lerp(980.0, 1460.0, (PI * u).sin()),
                3.2,
                Some((1850.0, 2400.0, 0.26)),
                3.0,
                |u| raised_bell(u, 0.26, 1.12) * (0.94 - i as f32 * 0.08),
                5,
            );
            buf.mix_mono(0.012 + i as f32 * 0.088, (i as f32 - 1.5) * 0.08, &ha);
        }
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.38, 0.092));
    }

    // (2) Australian Magpie (澳洲喜鹊笛鸟): warm liquid flute-like odd-harmonic warble
    {
        let mut buf = StereoBuf::new_ms(410);
        let w1 = render_syrinx_phrase(
            0.145,
            |u| 1060.0 + 480.0 * (PI * u).sin() + 110.0 * (TAU * 3.0 * u).sin(),
            |u| raised_bell(u, 0.24, 1.2),
            0.10,
            0.22,
            15.0,
            0.012,
            0.07,
            Some((1420.0, 2.8)),
            0xA21,
        );
        let w2 = render_syrinx_phrase(
            0.165,
            |u| lerp(1640.0, 1180.0, u) + 210.0 * (TAU * 2.5 * u).sin(),
            |u| raised_bell(u, 0.26, 1.2) * 0.92,
            0.10,
            0.20,
            13.0,
            0.010,
            0.07,
            Some((1520.0, 2.6)),
            0xA22,
        );
        buf.mix_mono(0.012, -0.10, &w1);
        buf.mix_mono(0.165, 0.12, &w2);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.38, 0.092));
    }

    // (3) Honeyeater (吸蜜鸟清甜双啭): downward hook then upward lift
    {
        let mut buf = StereoBuf::new_ms(340);
        let c1 = render_syrinx_phrase(
            0.105,
            |u| lerp(2780.0, 1940.0, u.powf(0.8)),
            |u| raised_bell(u, 0.24, 1.15),
            0.16,
            0.03,
            14.0,
            0.008,
            0.06,
            None,
            0xA31,
        );
        let c2 = render_syrinx_phrase(
            0.125,
            |u| lerp(1880.0, 2980.0, u.powf(0.75)),
            |u| raised_bell(u, 0.28, 1.15) * 0.95,
            0.16,
            0.03,
            16.0,
            0.008,
            0.06,
            None,
            0xA32,
        );
        buf.mix_mono(0.012, -0.12, &c1);
        buf.mix_mono(0.132, 0.12, &c2);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.36, 0.084));
    }

    // (4) Lyrebird flute (灌木琴鸟清越笛哨): graceful dual-interval woodland flute
    {
        let mut buf = StereoBuf::new_ms(400);
        let c1 = render_syrinx_phrase(
            0.130,
            |u| lerp(1396.91, 1760.00, u.powf(0.7)),
            |u| raised_bell(u, 0.28, 1.2),
            0.12,
            0.08,
            9.0,
            0.007,
            0.09,
            None,
            0xA41,
        );
        let c2 = render_syrinx_phrase(
            0.160,
            |u| lerp(2093.00, 1567.98, u.powf(0.85)),
            |u| raised_bell(u, 0.24, 1.2),
            0.12,
            0.07,
            10.0,
            0.007,
            0.09,
            None,
            0xA42,
        );
        buf.mix_mono(0.012, -0.08, &c1);
        buf.mix_mono(0.156, 0.10, &c2);
        pool.push(buf.finalize_wav(SpaceProfile::ForestCanopy, 0.36, 0.088));
    }

    pool
}

/// 11. AnimalArctic (MIUI 12.5 极地冰川, 5 Arctic species & glacier ice drop)
fn build_animal_arctic_pool() -> Vec<Vec<u8>> {
    let mut pool = Vec::with_capacity(5);

    // (0) Beluga song (白鲸空灵水下哨歌): pure soaring multi-inflection whistle
    {
        let mut buf = StereoBuf::new_ms(450);
        let song = render_syrinx_phrase(
            0.295,
            |u| {
                if u < 0.45 {
                    lerp(1380.0, 2420.0, (u / 0.45).powf(0.8))
                } else {
                    2420.0 - 520.0 * ((u - 0.45) / 0.55) + 180.0 * (PI * (u - 0.45) / 0.55).sin()
                }
            },
            |u| raised_bell(u, 0.32, 1.25),
            0.10,
            0.02,
            7.5,
            0.010,
            0.06,
            None,
            0xB01,
        );
        buf.mix_mono(0.014, 0.0, &song);
        pool.push(buf.finalize_wav(SpaceProfile::GlacierCave, 0.36, 0.086));
    }

    // (1) Harp Seal (竖琴海豹圆润轻吟): warm rounded upward throat-formant glide
    {
        let mut buf = StereoBuf::new_ms(410);
        let coo = render_formant_call(
            0.255,
            |u| lerp(380.0, 620.0, (PI * u * 0.78).sin()),
            |u| lerp(640.0, 1180.0, (PI * u * 0.78).sin()),
            3.6,
            Some((1400.0, 1950.0, 0.16)),
            3.0,
            |u| raised_bell(u, 0.34, 1.2),
            5,
        );
        buf.mix_mono(0.015, -0.06, &coo);
        pool.push(buf.finalize_wav(SpaceProfile::GlacierCave, 0.40, 0.098));
    }

    // (2) Arctic Tern (北极燕鸥海岸清鸣): airy coastal two-note call
    {
        let mut buf = StereoBuf::new_ms(400);
        let c1 = render_syrinx_phrase(
            0.115,
            |u| lerp(2480.0, 2720.0, u),
            |u| raised_bell(u, 0.25, 1.15),
            0.16,
            0.05,
            18.0,
            0.008,
            0.18,
            Some((2550.0, 2.8)),
            0xB21,
        );
        let c2 = render_syrinx_phrase(
            0.130,
            |u| lerp(2640.0, 2040.0, u.powf(0.85)),
            |u| raised_bell(u, 0.24, 1.18) * 0.90,
            0.15,
            0.04,
            14.0,
            0.008,
            0.20,
            Some((2300.0, 2.6)),
            0xB22,
        );
        buf.mix_mono(0.012, -0.18, &c1);
        buf.mix_mono(0.145, 0.18, &c2);
        pool.push(buf.finalize_wav(SpaceProfile::GlacierCave, 0.35, 0.082));
    }

    // (3) Beluga Bubbles (白鲸气泡颤鸣): playful chirp + underwater micro-bubbles
    {
        let mut buf = StereoBuf::new_ms(410);
        let chirp = render_syrinx_phrase(
            0.125,
            |u| lerp(1680.0, 2860.0, u.powf(0.68)) + 160.0 * (TAU * 3.0 * u).sin(),
            |u| raised_bell(u, 0.24, 1.15),
            0.12,
            0.0,
            24.0,
            0.010,
            0.06,
            None,
            0xB31,
        );
        let b1 = render_minnaert_drop(0.095, 740.0, 1.78, 0.024, 0.032, 0.0012, 0.10, 0xB32);
        let b2 = render_minnaert_drop(0.085, 980.0, 1.62, 0.020, 0.026, 0.0012, 0.08, 0xB33);
        let b1s: Vec<f32> = b1.into_iter().map(|s| s * 0.65).collect();
        let b2s: Vec<f32> = b2.into_iter().map(|s| s * 0.48).collect();
        buf.mix_mono(0.010, -0.10, &chirp);
        buf.mix_mono(0.148, 0.14, &b1s);
        buf.mix_mono(0.212, -0.16, &b2s);
        pool.push(buf.finalize_wav(SpaceProfile::GlacierCave, 0.37, 0.086));
    }

    // (4) Glacier Melt Drop (冰川融滴空谷回响): ice droplet blooming into glass harmonic tail
    {
        let mut buf = StereoBuf::new_ms(440);
        let drop = render_minnaert_drop(0.15, 783.99, 1.68, 0.030, 0.044, 0.0014, 0.16, 0xB41);
        let ice_tail = render_modal_strike(
            0.30,
            1567.98,
            &[(1.0, 1.0, 11.5), (2.756, 0.22, 21.0)],
            0.006,
            1.1,
            0.0,
            4000.0,
            400.0,
            0xB42,
        );
        let tail_soft: Vec<f32> = ice_tail.into_iter().map(|s| s * 0.44).collect();
        buf.mix_mono(0.008, -0.08, &drop);
        buf.mix_mono(0.048, 0.12, &tail_soft);
        pool.push(buf.finalize_wav(SpaceProfile::GlacierCave, 0.38, 0.088));
    }

    pool
}

// ---------------------------------------------------------------------------
// Static pool caching, non-repeating rotation & Win32 playback API
// ---------------------------------------------------------------------------

static PRESET_CURSORS: [AtomicUsize; 11] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];

fn built_in_index(preset: NotifSoundPreset) -> usize {
    match preset {
        NotifSoundPreset::SoftChime | NotifSoundPreset::SystemDefault | NotifSoundPreset::Custom => 0,
        NotifSoundPreset::WaterDrop => 1,
        NotifSoundPreset::Crystal => 2,
        NotifSoundPreset::Pebble => 3,
        NotifSoundPreset::Marimba => 4,
        NotifSoundPreset::DoubleBell => 5,
        NotifSoundPreset::NatureBirds => 6,
        NotifSoundPreset::AnimalRainforest => 7,
        NotifSoundPreset::AnimalSavanna => 8,
        NotifSoundPreset::AnimalAustralia => 9,
        NotifSoundPreset::AnimalArctic => 10,
    }
}

/// Returns the `'static` pool of pre-synthesized stereo WAV variants for `preset`.
/// All buffers live for `'static` so `PlaySoundW(SND_MEMORY | SND_ASYNC)` is always safe.
pub fn preset_wav_pool(preset: NotifSoundPreset) -> &'static [Vec<u8>] {
    static SOFT_CHIME: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static WATER_DROP: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static CRYSTAL: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static PEBBLE: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static MARIMBA: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static DOUBLE_BELL: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static NATURE_BIRDS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static ANIMAL_RAINFOREST: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static ANIMAL_SAVANNA: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static ANIMAL_AUSTRALIA: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static ANIMAL_ARCTIC: OnceLock<Vec<Vec<u8>>> = OnceLock::new();

    match preset {
        NotifSoundPreset::WaterDrop => WATER_DROP.get_or_init(build_water_drop_pool),
        NotifSoundPreset::Crystal => CRYSTAL.get_or_init(build_crystal_pool),
        NotifSoundPreset::Pebble => PEBBLE.get_or_init(build_pebble_pool),
        NotifSoundPreset::Marimba => MARIMBA.get_or_init(build_marimba_pool),
        NotifSoundPreset::DoubleBell => DOUBLE_BELL.get_or_init(build_double_bell_pool),
        NotifSoundPreset::NatureBirds => NATURE_BIRDS.get_or_init(build_nature_birds_pool),
        NotifSoundPreset::AnimalRainforest => {
            ANIMAL_RAINFOREST.get_or_init(build_animal_rainforest_pool)
        }
        NotifSoundPreset::AnimalSavanna => ANIMAL_SAVANNA.get_or_init(build_animal_savanna_pool),
        NotifSoundPreset::AnimalAustralia => {
            ANIMAL_AUSTRALIA.get_or_init(build_animal_australia_pool)
        }
        NotifSoundPreset::AnimalArctic => ANIMAL_ARCTIC.get_or_init(build_animal_arctic_pool),
        NotifSoundPreset::SoftChime | NotifSoundPreset::SystemDefault | NotifSoundPreset::Custom => {
            SOFT_CHIME.get_or_init(build_soft_chime_pool)
        }
    }
}

/// Returns the number of distinct dynamic variants in `preset`'s built-in pool.
#[allow(dead_code)]
pub fn preset_variant_count(preset: NotifSoundPreset) -> usize {
    preset_wav_pool(preset).len()
}

/// Returns the first (representative) stereo WAV bytes for `preset`.
#[allow(dead_code)]
pub fn preset_wav_bytes(preset: NotifSoundPreset) -> &'static [u8] {
    &preset_wav_pool(preset)[0]
}

static LAST_PLAYED: [AtomicUsize; 11] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];

/// Returns localized display labels for every variant in `preset`'s built-in pool.
pub fn preset_variant_labels(preset: NotifSoundPreset, zh: bool) -> &'static [&'static str] {
    match (preset, zh) {
        (NotifSoundPreset::SoftChime, true) => {
            &["C6-G6 暖铃", "D6-A6 轻铃", "Bb5-F6 柔光", "C6-E6-G6 三音渐入"]
        }
        (NotifSoundPreset::SoftChime, false) => {
            &["C6-G6 Warm", "D6-A6 Light", "Bb5-F6 Soft", "C6-E6-G6 Arpeggio"]
        }
        (NotifSoundPreset::WaterDrop, true) => &[
            "D5 清滴回响",
            "E5 明亮露珠",
            "F#5 池畔水滴",
            "G5 轻盈滴落",
            "C#5 深潭水珠",
            "A5 晶透微滴",
        ],
        (NotifSoundPreset::WaterDrop, false) => &[
            "D5 Echo Drop",
            "E5 Bright Dew",
            "F#5 Pond Drop",
            "G5 Crisp Drop",
            "C#5 Deep Drop",
            "A5 Crystal Dew",
        ],
        (NotifSoundPreset::Crystal, true) => {
            &["E6-B6 晶铃", "F6-C7 清晶", "G6-D7 琉璃", "D6-A6-D7 三音水晶"]
        }
        (NotifSoundPreset::Crystal, false) => {
            &["E6-B6 Ping", "F6-C7 Glass", "G6-D7 Prism", "D6-A6-D7 Cascade"]
        }
        (NotifSoundPreset::Pebble, true) => &["清润溪石", "温润木石", "明快小石", "沉稳卵石"],
        (NotifSoundPreset::Pebble, false) => {
            &["Brook Stone", "Warm Wood", "Crisp Pebble", "Soft Stone"]
        }
        (NotifSoundPreset::Marimba, true) => {
            &["F5-C6 玫瑰木", "G5-D6 明亮木琴", "D5-A5 醇厚木琴", "E5-B5 轻跃木琴"]
        }
        (NotifSoundPreset::Marimba, false) => {
            &["F5-C6 Rosewood", "G5-D6 Bright", "D5-A5 Mellow", "E5-B5 Light"]
        }
        (NotifSoundPreset::DoubleBell, true) => {
            &["G5-D6 风铃", "A5-E6 晴风铃", "B5-F#6 清风铃", "G5-B5-G6 三音风铃"]
        }
        (NotifSoundPreset::DoubleBell, false) => {
            &["G5-D6 Chime", "A5-E6 Breeze", "B5-F#6 Bright", "G5-B5-G6 Trio"]
        }
        (NotifSoundPreset::NatureBirds, true) => &[
            "山雀清啭",
            "画眉婉转",
            "柳莺双啼",
            "蓝鸲柔鸣",
            "夏夜蟋蟀",
            "知更鸟晨露",
        ],
        (NotifSoundPreset::NatureBirds, false) => &[
            "Great Tit",
            "Woodland Thrush",
            "Willow Warbler",
            "Bluebird",
            "Evening Cricket",
            "Morning Robin",
        ],
        (NotifSoundPreset::AnimalRainforest, true) => &[
            "波多黎各树蛙 Coquí",
            "热带绿鹦鹉",
            "巨嘴鸟与雨林钟雀",
            "红眼树蛙",
            "亚马逊鸣禽",
            "雨林水珠与树蛙",
        ],
        (NotifSoundPreset::AnimalRainforest, false) => &[
            "Coquí Tree Frog",
            "Tropical Parakeet",
            "Toucan & Bellbird",
            "Red-Eyed Frog",
            "Amazon Songbird",
            "Canopy Drop & Frog",
        ],
        (NotifSoundPreset::AnimalSavanna, true) => {
            &["草原狐獴", "非洲织布鸟", "草原铃鸟二重鸣", "草原斑鸠", "太阳鸟与鸣虫"]
        }
        (NotifSoundPreset::AnimalSavanna, false) => &[
            "Meerkat Chirp",
            "African Weaver",
            "Bellbird Duet",
            "Savanna Dove",
            "Sunbird & Cricket",
        ],
        (NotifSoundPreset::AnimalAustralia, true) => {
            &["澳洲钟矿鸟", "笑翠鸟轻啼", "澳洲喜鹊笛鸟", "澳洲吸蜜鸟", "灌木琴鸟"]
        }
        (NotifSoundPreset::AnimalAustralia, false) => &[
            "Bell Miner",
            "Kookaburra",
            "Australian Magpie",
            "Honeyeater",
            "Bush Lyrebird",
        ],
        (NotifSoundPreset::AnimalArctic, true) => {
            &["白鲸水下哨歌", "竖琴海豹轻吟", "北极燕鸥", "白鲸气泡颤鸣", "冰川融滴"]
        }
        (NotifSoundPreset::AnimalArctic, false) => &[
            "Beluga Song",
            "Harp Seal",
            "Arctic Tern",
            "Beluga Bubbles",
            "Glacier Melt Drop",
        ],
        (NotifSoundPreset::SystemDefault | NotifSoundPreset::Custom, _) => &[],
    }
}

/// Returns `(variant_label, 1_based_index, total_variants)` for the most recently played variant of `preset`.
pub fn last_played_variant_info(
    preset: NotifSoundPreset,
    zh: bool,
) -> Option<(&'static str, usize, usize)> {
    let labels = preset_variant_labels(preset, zh);
    if labels.is_empty() {
        return None;
    }
    let raw = LAST_PLAYED[built_in_index(preset)].load(Ordering::Relaxed);
    if raw == 0 {
        return None;
    }
    let idx = (raw - 1) % labels.len();
    Some((labels[idx], idx + 1, labels.len()))
}

/// Cycles cleanly through `preset`'s multi-variant WAV pool without immediate repeats.
pub fn next_preset_wav_bytes(preset: NotifSoundPreset) -> &'static [u8] {
    let pool = preset_wav_pool(preset);
    let slot = built_in_index(preset);
    let idx = PRESET_CURSORS[slot].fetch_add(1, Ordering::Relaxed) % pool.len();
    LAST_PLAYED[slot].store(idx + 1, Ordering::Relaxed);
    &pool[idx]
}

#[cfg(test)]
pub(crate) fn build_subtle_chime_wav() -> Vec<u8> {
    preset_wav_bytes(NotifSoundPreset::SoftChime).to_vec()
}

/// Validates that `path` points to a readable RIFF/WAVE file within a reasonable sound-effect size limit.
pub fn is_valid_wav_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || !(44..=16 * 1024 * 1024).contains(&meta.len()) {
        return false;
    }
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut hdr = [0u8; 12];
    use std::io::Read;
    f.read_exact(&mut hdr).is_ok() && &hdr[0..4] == b"RIFF" && &hdr[8..12] == b"WAVE"
}

fn play_wav_memory(wav: &'static [u8]) {
    unsafe {
        let _ = PlaySoundW(
            PCWSTR(wav.as_ptr() as *const u16),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

/// Plays the configured notification takeover sound (built-in stereo pool, Windows default, or custom `.wav`).
pub fn play_notif_sound(preset: NotifSoundPreset, custom_path: &str) {
    match preset {
        NotifSoundPreset::SystemDefault => {
            let ok = unsafe {
                PlaySoundW(
                    windows::core::w!("Notification.Default"),
                    None,
                    SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
                )
                .as_bool()
            };
            if !ok {
                play_wav_memory(next_preset_wav_bytes(NotifSoundPreset::SoftChime));
            }
        }
        NotifSoundPreset::Custom => {
            let trimmed = custom_path.trim();
            if !trimmed.is_empty() && is_valid_wav_file(Path::new(trimmed)) {
                let wide = crate::native::to_wide(trimmed);
                let ok = unsafe {
                    PlaySoundW(
                        PCWSTR(wide.as_ptr()),
                        None,
                        SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
                    )
                    .as_bool()
                };
                if ok {
                    return;
                }
            }
            play_wav_memory(next_preset_wav_bytes(NotifSoundPreset::SoftChime));
        }
        other => play_wav_memory(next_preset_wav_bytes(other)),
    }
}

/// Plays a short, non-blocking synthesized notification chime when Focus Assist silences OS toast sound.
#[allow(dead_code)]
pub fn play_subtle_notif_chime() {
    play_notif_sound(NotifSoundPreset::SoftChime, "");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_stereo_pcm16_wav_and_acoustics(preset: NotifSoundPreset, idx: usize, wav: &[u8]) {
        assert!(wav.len() > 44, "{preset:?}[{idx}] too short: {}", wav.len());
        assert_eq!(&wav[0..4], b"RIFF", "{preset:?}[{idx}] missing RIFF");
        assert_eq!(&wav[8..12], b"WAVE", "{preset:?}[{idx}] missing WAVE");
        assert_eq!(&wav[12..16], b"fmt ", "{preset:?}[{idx}] missing fmt ");
        let riff_size = u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff_size, wav.len() - 8, "{preset:?}[{idx}] bad RIFF size");
        let audio_fmt = u16::from_le_bytes(wav[20..22].try_into().unwrap());
        let channels = u16::from_le_bytes(wav[22..24].try_into().unwrap());
        let sample_rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
        let bits_per_sample = u16::from_le_bytes(wav[34..36].try_into().unwrap());
        assert_eq!(audio_fmt, 1, "{preset:?}[{idx}] must be PCM");
        assert_eq!(channels, 2, "{preset:?}[{idx}] must be stereo");
        assert_eq!(sample_rate, WAV_SAMPLE_RATE, "{preset:?}[{idx}] wrong sample rate");
        assert_eq!(bits_per_sample, 16, "{preset:?}[{idx}] must be 16-bit");
        assert_eq!(&wav[36..40], b"data", "{preset:?}[{idx}] missing data chunk");
        let data_size = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        assert_eq!(data_size, wav.len() - 44, "{preset:?}[{idx}] bad data size");
        assert_eq!(data_size % 4, 0, "{preset:?}[{idx}] unaligned stereo PCM16");

        let frames = data_size / 4;
        let mut peak_l = 0.0f32;
        let mut peak_r = 0.0f32;
        let mut samples = Vec::with_capacity(frames * 2);
        for f in 0..frames {
            let off = 44 + f * 4;
            let l = i16::from_le_bytes(wav[off..off + 2].try_into().unwrap()) as f32 / i16::MAX as f32;
            let r = i16::from_le_bytes(wav[off + 2..off + 4].try_into().unwrap()) as f32 / i16::MAX as f32;
            peak_l = peak_l.max(l.abs());
            peak_r = peak_r.max(r.abs());
            samples.push(l);
            samples.push(r);
        }
        let peak = peak_l.max(peak_r);
        assert!(
            (0.12..=0.55).contains(&peak),
            "{preset:?}[{idx}] peak {peak:.4} outside [0.12, 0.55]"
        );
        assert!(
            peak_l > 0.05 && peak_r > 0.05,
            "{preset:?}[{idx}] stereo channel inactive: L={peak_l:.4} R={peak_r:.4}"
        );
        let thresh = peak * 0.05;
        let mut sum_sq = 0.0f64;
        let mut active = 0usize;
        for &s in &samples {
            if s.abs() >= thresh {
                sum_sq += (s as f64) * (s as f64);
                active += 1;
            }
        }
        let rms = (sum_sq / active.max(1) as f64).sqrt() as f32;
        assert!(
            (0.015..=0.25).contains(&rms),
            "{preset:?}[{idx}] active RMS {rms:.4} outside [0.015, 0.25]"
        );
        // Click-free start and end boundaries
        let start_abs = samples[0].abs().max(samples[1].abs());
        let end_abs = samples[samples.len() - 1]
            .abs()
            .max(samples[samples.len() - 2].abs());
        assert!(start_abs < 0.02, "{preset:?}[{idx}] click at start: {start_abs:.4}");
        assert!(end_abs < 0.02, "{preset:?}[{idx}] click at end: {end_abs:.4}");
    }

    #[test]
    fn all_builtin_preset_pools_have_distinct_click_free_stereo_wavs() {
        for &preset in NotifSoundPreset::ALL_BUILT_IN {
            let pool = preset_wav_pool(preset);
            assert_eq!(preset_variant_count(preset), pool.len());
            assert!(pool.len() >= 4, "{preset:?} should have at least 4 variants");
            for (i, wav) in pool.iter().enumerate() {
                assert_valid_stereo_pcm16_wav_and_acoustics(preset, i, wav);
                for (j, other) in pool.iter().enumerate().skip(i + 1) {
                    assert_ne!(wav, other, "{preset:?} variants {i} and {j} must be distinct");
                }
            }
        }
    }

    #[test]
    fn next_preset_wav_bytes_cycles_without_immediate_repeats_and_wraps() {
        for &preset in NotifSoundPreset::ALL_BUILT_IN {
            let pool = preset_wav_pool(preset);
            let count = pool.len();
            let seq: Vec<*const u8> = (0..count * 2)
                .map(|_| next_preset_wav_bytes(preset).as_ptr())
                .collect();
            for pair in seq.windows(2) {
                assert_ne!(pair[0], pair[1], "{preset:?} repeated consecutively");
            }
            for i in 0..count {
                assert_eq!(seq[i], seq[i + count], "{preset:?} did not wrap cleanly");
            }
            let mut uniq = seq[..count].to_vec();
            uniq.sort();
            uniq.dedup();
            assert_eq!(uniq.len(), count, "{preset:?} did not visit all variants");
        }
    }

    #[test]
    fn variant_labels_match_pools_and_track_last_played() {
        for &preset in NotifSoundPreset::ALL_BUILT_IN {
            let count = preset_wav_pool(preset).len();
            let zh_labels = preset_variant_labels(preset, true);
            let en_labels = preset_variant_labels(preset, false);
            assert_eq!(zh_labels.len(), count, "{preset:?} zh labels count mismatch");
            assert_eq!(en_labels.len(), count, "{preset:?} en labels count mismatch");
            assert!(zh_labels.iter().all(|l| !l.is_empty()));
            assert!(en_labels.iter().all(|l| !l.is_empty()));
            let _ = next_preset_wav_bytes(preset);
            let (zh_lbl, zh_idx, zh_total) =
                last_played_variant_info(preset, true).expect("zh last played should exist");
            let (en_lbl, en_idx, en_total) =
                last_played_variant_info(preset, false).expect("en last played should exist");
            assert!(!zh_lbl.is_empty() && !en_lbl.is_empty());
            assert_eq!(zh_total, count);
            assert_eq!(en_total, count);
            assert!((1..=count).contains(&zh_idx));
            assert!((1..=count).contains(&en_idx));
            assert_eq!(zh_lbl, zh_labels[zh_idx - 1]);
            assert_eq!(en_lbl, en_labels[en_idx - 1]);
        }
        assert!(last_played_variant_info(NotifSoundPreset::SystemDefault, true).is_none());
        assert!(last_played_variant_info(NotifSoundPreset::Custom, false).is_none());
    }
}
