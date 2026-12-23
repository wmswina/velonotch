/// Critically damped spring integrator for silky 60/120/144Hz Notch & Dock motion.
/// Zero heap allocations per frame.
#[derive(Debug, Clone, Copy)]
pub struct Spring1D {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring1D {
    pub fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness,
            damping,
        }
    }

    #[inline]
    pub fn step(&mut self, dt: f32) -> f32 {
        let displacement = self.value - self.target;
        let force = -self.stiffness * displacement - self.damping * self.velocity;
        self.velocity += force * dt;
        self.value += self.velocity * dt;
        self.value
    }

    #[inline]
    pub fn is_settled(&self, epsilon: f32) -> bool {
        (self.value - self.target).abs() < epsilon && self.velocity.abs() < epsilon * 4.0
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Spring2D {
    pub width: Spring1D,
    pub height: Spring1D,
}

impl Spring2D {
    pub fn new(w: f32, h: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            width: Spring1D::new(w, stiffness, damping),
            height: Spring1D::new(h, stiffness, damping),
        }
    }

    pub fn set_target(&mut self, w: f32, h: f32) {
        self.width.target = w;
        self.height.target = h;
    }

    pub fn step(&mut self, dt: f32) -> (f32, f32) {
        (self.width.step(dt), self.height.step(dt))
    }

    pub fn is_settled(&self, epsilon: f32) -> bool {
        self.width.is_settled(epsilon) && self.height.is_settled(epsilon)
    }
}

/// Parabolic cosine magnification curve used by the Bottom Smart Dock.
#[inline]
pub fn dock_cosine_scale(distance_px: f32, radius_px: f32, max_scale: f32) -> f32 {
    if distance_px >= radius_px {
        return 1.0;
    }
    let normalized = distance_px / radius_px;
    let bell = 0.5 * (1.0 + (normalized * std::f32::consts::PI).cos());
    1.0 + (max_scale - 1.0) * bell
}
