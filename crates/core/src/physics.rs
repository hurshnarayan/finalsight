//! Frame-rate-independent damped spring physics and water-wave motion helpers.

use std::f32::consts::TAU;

const CRITICAL_EPSILON: f32 = 1e-4;
const SETTLE_POS_EPSILON: f32 = 0.002;
const SETTLE_VEL_EPSILON: f32 = 0.01;

/// Spring timing and bounce specification (`omega = 2*pi/duration`, `zeta = 1 - bounce`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSpec {
    pub duration: f32,
    pub bounce: f32,
}

impl SpringSpec {
    pub const fn new(duration: f32, bounce: f32) -> Self {
        Self { duration, bounce }
    }

    pub fn omega(self) -> f32 {
        TAU / self.duration.max(0.01)
    }

    pub fn zeta(self) -> f32 {
        if self.bounce >= 0.0 {
            (1.0 - self.bounce).max(0.0)
        } else {
            1.0 / (1.0 + self.bounce).max(0.01)
        }
    }
}

/// Crisp fluid swell for notch gorge expansion and state morphs.
pub const WATER_SWELL: SpringSpec = SpringSpec::new(0.24, 0.12);
/// Snappy water-surface settle for panel glide and card reveal.
pub const WATER_MORPH: SpringSpec = SpringSpec::new(0.20, 0.08);
/// Responsive liquid trail for cursor-following arrowhead and cue.
pub const WATER_TRAIL: SpringSpec = SpringSpec::new(0.16, 0.06);
/// Fast critically-damped fade for opacity transitions.
pub const WATER_FADE: SpringSpec = SpringSpec::new(0.14, 0.0);

/// Exact analytical damped harmonic oscillator state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub target: f32,
}

impl Spring {
    pub const fn at(x: f32) -> Self {
        Self {
            x,
            v: 0.0,
            target: x,
        }
    }

    pub fn jump(&mut self, x: f32) {
        self.x = x;
        self.v = 0.0;
        self.target = x;
    }

    pub fn settled(&self) -> bool {
        (self.x - self.target).abs() < SETTLE_POS_EPSILON && self.v.abs() < SETTLE_VEL_EPSILON
    }

    /// Advance the spring toward `target` by `dt` seconds.
    pub fn step_to(&mut self, target: f32, spec: SpringSpec, dt: f32) {
        self.target = target;
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        let dt = dt.min(0.1);
        let omega = spec.omega();
        let zeta = spec.zeta();
        let x0 = self.x - self.target;
        let v0 = self.v;

        if zeta < 1.0 - CRITICAL_EPSILON {
            let decay = zeta * omega;
            let omega_d = omega * (1.0 - zeta * zeta).sqrt();
            let exp = (-decay * dt).exp();
            let (sin, cos) = (omega_d * dt).sin_cos();
            let sin_over_d = sin / omega_d;
            self.x = self.target + exp * (x0 * (cos + decay * sin_over_d) + v0 * sin_over_d);
            self.v = exp * (-x0 * omega * omega * sin_over_d + v0 * (cos - decay * sin_over_d));
        } else if zeta > 1.0 + CRITICAL_EPSILON {
            let root = (zeta * zeta - 1.0).sqrt();
            let root_sum = zeta + root;
            let slow_root = -omega / root_sum;
            let fast_root = -omega * root_sum;
            let denom = slow_root - fast_root;
            let slow_exp = (slow_root * dt).exp();
            let fast_exp = (fast_root * dt).exp();
            let p00 = (-fast_root * slow_exp + slow_root * fast_exp) / denom;
            let p01 = (slow_exp - fast_exp) / denom;
            let p10 = slow_root * fast_root * (fast_exp - slow_exp) / denom;
            let p11 = (slow_root * slow_exp - fast_root * fast_exp) / denom;
            self.x = self.target + p00 * x0 + p01 * v0;
            self.v = p10 * x0 + p11 * v0;
        } else {
            let exp = (-omega * dt).exp();
            let c = v0 + omega * x0;
            self.x = self.target + (x0 + c * dt) * exp;
            self.v = (v0 - omega * c * dt) * exp;
        }

        if self.settled() {
            self.x = self.target;
            self.v = 0.0;
        }
    }
}

/// Compute normalized [0, 1] water-ripple bar heights for 5 vertical bars at `phase` radians.
pub fn water_bars(phase: f32, energy: f32) -> [f32; 5] {
    let energy = energy.clamp(0.0, 1.0);
    let mut bars = [0.22_f32; 5];
    for (index, bar) in bars.iter_mut().enumerate() {
        let offset = index as f32 * 0.85;
        let primary = (phase * 3.4 - offset).sin();
        let harmonic = (phase * 5.2 - offset * 1.4).cos() * 0.35;
        let envelope = 1.0 - ((index as f32 - 2.0).abs() * 0.16);
        let wave = ((primary + harmonic) * 0.5 + 0.5).clamp(0.0, 1.0);
        *bar = (0.20 + energy * envelope * (0.20 + 0.60 * wave)).clamp(0.16, 1.0);
    }
    bars
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target_with_bounce() {
        let mut spring = Spring::at(0.0);
        let mut peak = 0.0_f32;
        for _ in 0..80 {
            spring.step_to(1.0, WATER_SWELL, 1.0 / 60.0);
            peak = peak.max(spring.x);
        }
        assert!(
            peak > 1.0,
            "underdamped water swell should overshoot slightly"
        );
        assert!((spring.x - 1.0).abs() < 0.01);
    }

    #[test]
    fn water_bars_stay_bounded() {
        let bars = water_bars(1.75, 1.0);
        assert!(bars.iter().all(|&b| (0.16..=1.0).contains(&b)));
    }
}
