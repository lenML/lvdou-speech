//! Deterministic Gaussian noise matching the reference engine.

pub struct Rng {
    state: u32,
    spare: f32,
    has_spare: bool,
}

impl Rng {
    pub const fn new(seed: u32) -> Self {
        Self {
            state: seed,
            spare: 0.0,
            has_spare: false,
        }
    }

    pub fn uniform(&mut self) -> f64 {
        let mut value = self.state;
        value ^= value << 13;
        value ^= value >> 17;
        value ^= value << 5;
        self.state = value;
        (value as f64 + 0.5) / 4_294_967_296.0
    }

    pub fn gaussian(&mut self) -> f32 {
        if self.has_spare {
            self.has_spare = false;
            return self.spare;
        }
        let radius = (-2.0 * self.uniform().ln()).sqrt();
        let angle = 2.0 * std::f64::consts::PI * self.uniform();
        self.spare = (radius * angle.sin()) as f32;
        self.has_spare = true;
        (radius * angle.cos()) as f32
    }
}
