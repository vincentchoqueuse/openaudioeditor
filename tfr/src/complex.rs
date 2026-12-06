//! The complex numbers the library computes with (f64), with just the operations the transforms need.
//! Our own small type keeps the crate free of dependencies.

use core::ops::{Add, AddAssign, Div, Mul, Neg, Sub};

/// A complex number in f64.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct C64 {
    /// Real part.
    pub re: f64,
    /// Imaginary part.
    pub im: f64,
}

impl C64 {
    /// 0
    pub const ZERO: C64 = C64 { re: 0.0, im: 0.0 };
    /// i
    pub const I: C64 = C64 { re: 0.0, im: 1.0 };

    /// re + i·im
    pub const fn new(re: f64, im: f64) -> Self {
        C64 { re, im }
    }
    /// e^{iθ}
    pub fn cis(theta: f64) -> Self {
        C64::new(theta.cos(), theta.sin())
    }
    /// The conjugate.
    pub fn conj(self) -> Self {
        C64::new(self.re, -self.im)
    }
    /// |z|²
    pub fn norm_sqr(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
    /// |z|
    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }
    /// The argument, in (−π, π].
    pub fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }
    /// z · k for a real k.
    pub fn scale(self, k: f64) -> Self {
        C64::new(self.re * k, self.im * k)
    }
}

impl Add for C64 {
    type Output = C64;
    fn add(self, o: C64) -> C64 {
        C64::new(self.re + o.re, self.im + o.im)
    }
}
impl AddAssign for C64 {
    fn add_assign(&mut self, o: C64) {
        self.re += o.re;
        self.im += o.im;
    }
}
impl Sub for C64 {
    type Output = C64;
    fn sub(self, o: C64) -> C64 {
        C64::new(self.re - o.re, self.im - o.im)
    }
}
impl Neg for C64 {
    type Output = C64;
    fn neg(self) -> C64 {
        C64::new(-self.re, -self.im)
    }
}
impl Mul for C64 {
    type Output = C64;
    fn mul(self, o: C64) -> C64 {
        C64::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
}
impl Div for C64 {
    type Output = C64;
    fn div(self, o: C64) -> C64 {
        let d = o.norm_sqr();
        C64::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic() {
        let a = C64::new(1.0, 2.0);
        let b = C64::new(-3.0, 0.5);
        let q = (a * b) / b;
        assert!((q - a).abs() < 1e-15);
        assert!((C64::cis(0.7).abs() - 1.0).abs() < 1e-15);
        assert_eq!(C64::I * C64::I, C64::new(-1.0, 0.0));
    }
}
