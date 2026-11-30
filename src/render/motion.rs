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
        let dt = dt.clamp(0.001, 0.033);
        let omega = (2.0 * std::f32::consts::PI) / self.response;
        let k = omega * omega;
        let c = 2.0 * (1.0 - self.bounce) * omega;

        // Semi-implicit Euler sub-stepped twice for crisp unconditional stability
        let sub_dt = dt * 0.5;
        for _ in 0..2 {
            let disp = self.value - self.target;
            let accel = -k * disp - c * self.velocity;
            self.velocity += accel * sub_dt;
            self.value += self.velocity * sub_dt;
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
            // Sub-step if dt exceeds spring's step clamp for faithful preview across slow durations
            let sub_steps = ((dt / 0.025).ceil() as usize).max(1);
            let sdt = dt / sub_steps as f32;
            for _ in 0..sub_steps {
                let _ = sp.step(sdt);
            }
        }
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
