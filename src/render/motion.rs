use crate::config::DockAnimPreset;

/// Unified Spring & Easing Motion Engine (inspired by Apple HIG, Seelen UI & Atrium)

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub response: f32,
    pub bounce: f32,
}

impl Spring {
    pub fn new(initial: f32, response: f32, bounce: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            response: response.max(0.06),
            bounce: bounce.clamp(-0.5, 0.8),
        }
    }

    pub fn with_params(initial: f32, response: f32, bounce: f32) -> Self {
        Self::new(initial, response, bounce)
    }

    pub fn pop(initial: f32) -> Self {
        Self::new(initial, 0.30, 0.28)
    }

    pub fn smooth(initial: f32) -> Self {
        Self::new(initial, 0.36, 0.10)
    }

    pub fn dock_preset(preset: DockAnimPreset, initial: f32) -> Self {
        let (resp, bounce) = preset.default_params();
        Self::new(initial, resp, bounce)
    }

    pub fn snap(&mut self, val: f32) {
        self.value = val;
        self.target = val;
        self.velocity = 0.0;
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Advances spring by `dt` seconds. Returns `true` if still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.value.is_finite() || !self.velocity.is_finite() || !self.target.is_finite() {
            self.value = if self.target.is_finite() { self.target } else { 0.0 };
            self.velocity = 0.0;
            return false;
        }

        if dt.is_finite() && dt > 0.0 {
            let response = (self.response as f64).max(1e-4);
            let omega = (2.0 * std::f64::consts::PI) / response;
            let zeta = (1.0 - self.bounce as f64).max(0.0);
            let x0 = self.value as f64 - self.target as f64;
            let v0 = self.velocity as f64;
            let t = dt as f64;

            let (x, v) = if (zeta - 1.0).abs() < 1e-5 {
                let decay = (-omega * t).exp();
                let c2 = v0 + omega * x0;
                (decay * (x0 + c2 * t), decay * (v0 - omega * c2 * t))
            } else if zeta < 1.0 {
                let omega_d = omega * (1.0 - zeta * zeta).sqrt();
                let decay = (-zeta * omega * t).exp();
                let (sin_wt, cos_wt) = (omega_d * t).sin_cos();
                let b = (v0 + zeta * omega * x0) / omega_d;
                (
                    decay * (x0 * cos_wt + b * sin_wt),
                    decay * (v0 * cos_wt
                        - ((omega * omega * x0 + zeta * omega * v0) / omega_d) * sin_wt),
                )
            } else {
                let s = (zeta * zeta - 1.0).sqrt();
                let r2 = -omega * (zeta + s);
                let r1 = -omega / (zeta + s);
                let c1 = (v0 - r2 * x0) / (r1 - r2);
                let c2 = x0 - c1;
                let e1 = (r1 * t).exp();
                let e2 = (r2 * t).exp();
                (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
            };
            self.value = (self.target as f64 + x) as f32;
            self.velocity = v as f32;
        }

        if (self.value - self.target).abs() < 0.0008 && self.velocity.abs() < 0.005 {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

pub fn approach(current: f32, target: f32, rate: f32, dt: f32) -> (f32, bool) {
    let diff = target - current;
    if diff.abs() < 0.0015 {
        return (target, false);
    }
    let alpha = 1.0 - (-rate * dt.clamp(0.001, 0.05)).exp();
    (current + diff * alpha, true)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

pub fn ease_out_back(t: f32, s: f32) -> f32 {
    let u = t.clamp(0.0, 1.0) - 1.0;
    1.0 + (s + 1.0) * u * u * u + s * u * u
}

/// Quantizes jittery VSync frame intervals (`DwmFlush`) to nominal display steps
/// while preserving accumulated phase drift so animations neither wobble nor slow down.
pub fn pace_vsync_dt(raw_dt: f32, refresh_hz: u32, carry_sec: &mut f32) -> f32 {
    let nominal = 1.0 / (refresh_hz.clamp(30, 500) as f32);
    if !raw_dt.is_finite() || raw_dt <= 0.0 {
        *carry_sec = 0.0;
        return nominal.clamp(0.002, 0.033);
    }
    if !carry_sec.is_finite() {
        *carry_sec = 0.0;
    }
    let clamped_raw = raw_dt.clamp(0.0005, 0.050);
    let total = (*carry_sec + clamped_raw).clamp(0.0, 0.050);

    if clamped_raw >= 0.35 * nominal
        && clamped_raw <= 1.65 * nominal
        && total >= 0.50 * nominal
        && total <= 1.65 * nominal
    {
        *carry_sec = (total - nominal).clamp(-0.5 * nominal, 0.5 * nominal);
        return nominal.clamp(0.002, 0.033);
    }

    if total > 1.65 * nominal {
        let mult = (total / nominal).round().max(1.0);
        let step = (mult * nominal).clamp(0.002, 0.033);
        *carry_sec = (total - step).clamp(-0.5 * nominal, 0.5 * nominal);
        return step;
    }

    *carry_sec = 0.0;
    clamped_raw.clamp(0.002, 0.033)
}

/// Samples a normalized `0.0 -> 1.0` spring response curve over `duration` seconds
/// for the interactive Motion Lab chart in Settings.
pub fn sample_spring_curve(response: f32, bounce: f32, samples: usize, duration: f32) -> Vec<(f32, f32)> {
    let count = samples.max(8);
    let dur = duration.max(0.2);
    let dt = dur / (count - 1) as f32;
    let mut sp = Spring::with_params(0.0, response, bounce);
    sp.set_target(1.0);
    let mut pts = Vec::with_capacity(count);
    for i in 0..count {
        let t_frac = i as f32 / (count - 1) as f32;
        pts.push((t_frac, sp.value));
        if i + 1 < count {
            sp.step(dt);
        }
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_is_bounded_and_settles_across_presets() {
        let target = 1.0;
        for response in [0.06, 0.08, 0.10, 0.11, 0.16, 0.24, 0.36, 0.45] {
            for bounce in [-0.5, -0.2, 0.0, 1e-6, -1e-6, 0.15, 0.4, 0.8] {
                let mut sp = Spring::new(0.0, response, bounce);
                sp.set_target(target);
                for _ in 0..120 {
                    sp.step(0.033);
                    assert!(sp.value.is_finite() && sp.velocity.is_finite());
                    assert!(sp.value.abs() < 10.0, "response={response}, bounce={bounce}");
                }
                assert!((sp.value - target).abs() < 0.001);
            }
        }
    }

    #[test]
    fn spring_agrees_across_frame_rates() {
        for bounce in [-0.4, 0.0, 0.4] {
            let mut full = Spring::new(0.14, 0.18, bounce);
            full.set_target(1.0);
            full.velocity = -0.7;
            let mut halves = full;
            let mut quarters = full;

            assert!(full.step(0.032));
            for _ in 0..2 {
                assert!(halves.step(0.016));
            }
            for _ in 0..4 {
                assert!(quarters.step(0.008));
            }
            for sp in [halves, quarters] {
                assert!((sp.value - full.value).abs() < 1e-4, "bounce={bounce}");
                assert!((sp.velocity - full.velocity).abs() < 1e-4, "bounce={bounce}");
            }
        }
    }

    #[test]
    fn spring_settles_after_large_steps() {
        for bounce in [-0.5, 0.0, 0.8] {
            for dt in [10.0, f32::MAX] {
                let mut sp = Spring::new(0.0, 0.45, bounce);
                sp.set_target(1.0);
                assert!(!sp.step(dt));
                assert_eq!((sp.value, sp.velocity), (1.0, 0.0));
            }
        }
    }

    #[test]
    fn spring_guards_invalid_state_and_skips_invalid_time() {
        let mut sp = Spring::pop(0.0);
        sp.set_target(1.0);
        for dt in [0.0, -0.1, f32::NAN, f32::INFINITY] {
            assert!(sp.step(dt));
            assert_eq!((sp.value, sp.velocity), (0.0, 0.0));
        }
        sp.value = 0.9999;
        assert!(!sp.step(0.0));
        assert_eq!(sp.value, 1.0);
        sp.velocity = f32::INFINITY;
        assert!(!sp.step(0.016));
        assert_eq!((sp.value, sp.velocity), (1.0, 0.0));
        sp.set_target(f32::NAN);
        assert!(!sp.step(0.016));
        assert_eq!((sp.value, sp.velocity), (0.0, 0.0));
    }

    #[test]
    fn spring_and_easings_converge_cleanly() {
        let mut sp = Spring::pop(0.92);
        sp.set_target(1.0);
        let mut moving = true;
        for _ in 0..120 {
            moving = sp.step(0.016);
            assert!(sp.value.is_finite());
        }
        assert!(!moving);
        assert!((sp.value - 1.0).abs() < 0.001);
        assert!((ease_out_cubic(0.0) - 0.0).abs() < 1e-6);
        assert!((ease_out_cubic(1.0) - 1.0).abs() < 1e-6);
        assert!(ease_out_back(0.6, 1.4) > 0.9);
    }

    #[test]
    fn spring_curve_sampler_reflects_bounce_and_settles() {
        let bouncy = sample_spring_curve(0.18, 0.42, 64, 1.2);
        assert_eq!(bouncy.len(), 64);
        assert!((bouncy[0].1 - 0.0).abs() < 1e-5);
        let peak = bouncy.iter().map(|p| p.1).fold(0.0f32, f32::max);
        assert!(peak > 1.03, "bouncy preset should overshoot 1.0, peak={peak}");
        assert!((bouncy.last().unwrap().1 - 1.0).abs() < 0.03);

        let smooth = sample_spring_curve(0.24, 0.0, 64, 1.2);
        let smooth_peak = smooth.iter().map(|p| p.1).fold(0.0f32, f32::max);
        assert!(smooth_peak <= 1.005, "critically damped should not overshoot, peak={smooth_peak}");
        assert!(peak > smooth_peak);
    }

    #[test]
    fn pace_vsync_dt_absorbs_sawtooth_jitter_without_drift() {
        let sawtooth_ms = [5.10, 11.30, 5.00, 12.35, 5.06, 10.49, 5.74, 11.83, 4.34, 11.60];
        let nominal = 1.0 / 120.0;
        let mut carry = 0.0;
        let mut sum_paced = 0.0;
        let sum_raw: f32 = sawtooth_ms.iter().map(|ms| ms * 0.001).sum();
        for ms in sawtooth_ms {
            let step = pace_vsync_dt(ms * 0.001, 120, &mut carry);
            assert!((step - nominal).abs() < 1e-6, "expected nominal 120Hz step, got {step}");
            sum_paced += step;
        }
        assert!((sum_paced - sum_raw).abs() < 0.002, "drift={}", (sum_paced - sum_raw).abs());
    }

    #[test]
    fn pace_vsync_dt_preserves_60hz_pacing_and_handles_invalid_inputs() {
        let mut carry = 0.0;
        for _ in 0..5 {
            let step = pace_vsync_dt(1.0 / 60.0, 120, &mut carry);
            assert!((step - 1.0 / 60.0).abs() < 1e-5, "step={step}");
        }
        let fast = pace_vsync_dt(0.001, 120, &mut carry);
        assert!((fast - 0.002).abs() < 1e-6);
        assert_eq!(carry, 0.0);

        for invalid in [0.0, -0.5, f32::NAN, f32::INFINITY] {
            carry = 0.003;
            let step = pace_vsync_dt(invalid, 120, &mut carry);
            assert!((step - 1.0 / 120.0).abs() < 1e-6);
            assert_eq!(carry, 0.0);
        }
    }
}
