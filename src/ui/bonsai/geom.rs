#![allow(dead_code)]
use std::ops::{Add, Mul, Neg, Sub};

pub const PI: f32 = std::f32::consts::PI;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GP {
    pub x: f32,
    pub y: f32,
}

impl GP {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn dist(self, o: GP) -> f32 {
        (o - self).len()
    }
    pub fn norm(self) -> GP {
        let l = self.len();
        if l > 1e-5 {
            self * (1.0 / l)
        } else {
            GP::new(1.0, 0.0)
        }
    }
    /// Right-hand normal in screen-style coordinates (x right, y down).
    pub fn perp(self) -> GP {
        GP::new(-self.y, self.x)
    }
    pub fn lerp(self, o: GP, t: f32) -> GP {
        self + (o - self) * t
    }
}

impl Add for GP {
    type Output = GP;
    fn add(self, o: GP) -> GP {
        GP::new(self.x + o.x, self.y + o.y)
    }
}
impl Sub for GP {
    type Output = GP;
    fn sub(self, o: GP) -> GP {
        GP::new(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for GP {
    type Output = GP;
    fn mul(self, k: f32) -> GP {
        GP::new(self.x * k, self.y * k)
    }
}
impl Neg for GP {
    type Output = GP;
    fn neg(self) -> GP {
        GP::new(-self.x, -self.y)
    }
}

pub struct Rng {
    s: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { s: seed | 1 }
    }
    pub fn next(&mut self) -> u32 {
        let mut x = self.s;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.s = x;
        (x >> 32) as u32
    }
    pub fn unit(&mut self) -> f32 {
        self.next() as f32 / u32::MAX as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }
    pub fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
    pub fn usize(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { self.next() as usize % n }
    }
}

pub fn hash_u(seed: u64, salt: u64) -> f32 {
    let mut x = seed ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x >> 33) & 0x7fff) as f32 / 32767.0
}

pub fn cubic(p0: GP, p1: GP, p2: GP, p3: GP, t: f32) -> GP {
    let u = 1.0 - t;
    p0 * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + p3 * (t * t * t)
}

pub fn cubic_path(p0: GP, p1: GP, p2: GP, p3: GP, steps: usize) -> Vec<GP> {
    (0..=steps)
        .map(|i| cubic(p0, p1, p2, p3, i as f32 / steps.max(1) as f32))
        .collect()
}

pub fn gnarl_path(p0: GP, p1: GP, p2: GP, p3: GP, steps: usize, seed: u64, amp: f32) -> Vec<GP> {
    let mut path = cubic_path(p0, p1, p2, p3, steps);
    let phase = hash_u(seed, 17) * 2.0 * PI;
    let k = 1.45 + 0.7 * hash_u(seed, 23);
    for i in 1..steps {
        let t = i as f32 / steps as f32;
        let before = path[i - 1];
        let after = path[(i + 1).min(steps)];
        let n = (after - before).norm().perp();
        let wig = (PI * t).sin() * (PI * k * t + phase).sin() * amp;
        path[i] = path[i] + n * wig;
    }
    path
}

pub fn sample_path(path: &[GP], t: f32) -> GP {
    if path.is_empty() {
        return GP::default();
    }
    if path.len() == 1 {
        return path[0];
    }
    let s = t.clamp(0.0, 1.0) * (path.len() - 1) as f32;
    let i = (s.floor() as usize).min(path.len() - 2);
    path[i].lerp(path[i + 1], s - i as f32)
}

#[allow(dead_code)]
pub fn tangent_at(path: &[GP], t: f32) -> GP {
    let a = sample_path(path, (t - 0.025).max(0.0));
    let b = sample_path(path, (t + 0.025).min(1.0));
    (b - a).norm()
}
