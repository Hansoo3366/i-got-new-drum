//! 1점 접촉의 이산 기울기 풀이. F = k·η^1.5, 힘이 스텝 동안 일정할 때 에너지를 보존한다.
use crate::math::sqrt;

#[derive(Debug, Clone, Copy)]
pub struct Law(pub f64);

impl Law {
    pub fn potential(self, e: f64) -> f64 {
        if e <= 0.0 {
            0.0
        } else {
            0.4 * self.0 * e * e * sqrt(e)
        }
    }

    pub fn force(self, e: f64) -> f64 {
        if e <= 0.0 {
            0.0
        } else {
            self.0 * e * sqrt(e)
        }
    }

    /// (F, dF/db), F = (V(b) - V(a))/(b - a). V = 0.4k·x^2.5에서 y = √x로 두면 뺄셈 소거가 없다.
    fn secant(self, a: f64, b: f64, ya: f64) -> (f64, f64) {
        let c = 0.4 * self.0;
        if a > 0.0 && b > 0.0 {
            let yb = sqrt(b);
            let p = (((yb + ya) * yb + ya * ya) * yb + ya * ya * ya) * yb + ya * ya * ya * ya;
            let dp = ((4.0 * yb + 3.0 * ya) * yb + 2.0 * ya * ya) * yb + ya * ya * ya;
            let q = ya + yb;
            (c * p / q, c * (dp * q - p) / (q * q) / (2.0 * yb))
        } else if b > 0.0 {
            let f = c * b * b * sqrt(b) / (b - a);
            (f, (self.force(b) - f) / (b - a))
        } else if a > 0.0 {
            let f = c * a * a * ya / (a - b);
            (f, f / (a - b))
        } else {
            (0.0, 0.0)
        }
    }

    /// s = s_free - g·F(s)의 힘. F는 s에 대해 비감소라 해가 하나다.
    /// e는 시작 간격, s는 간격의 변화, g는 힘 1 N이 간격을 줄이는 양이다.
    pub fn solve(self, e: f64, s_free: f64, g: f64) -> f64 {
        if e <= 0.0 && e + s_free <= 0.0 {
            return 0.0;
        }
        let ya = if e > 0.0 { sqrt(e) } else { 0.0 };
        let (f_hi, mut slope) = self.secant(e, e + s_free, ya);
        if f_hi <= 0.0 {
            return 0.0;
        }
        let (mut lo, mut hi) = (s_free - g * f_hi, s_free);
        let (mut s, mut f) = (s_free, f_hi);
        let tol = 4.0 * f64::EPSILON * (s_free.abs() + e.abs());
        for _ in 0..100 {
            let r = s - s_free + g * f;
            if r > 0.0 {
                hi = s;
            } else {
                lo = s;
            }
            let newton = s - r / (1.0 + g * slope.max(0.0));
            // 수렴했으면 멈춘다. 구간 끝에서 이분하면 해에서 튕겨 나갔다 되돌아온다.
            if (newton - s).abs() <= tol {
                (f, _) = self.secant(e, e + newton.clamp(lo, hi), ya);
                break;
            }
            s = if newton > lo && newton < hi {
                newton
            } else {
                0.5 * (lo + hi)
            };
            (f, slope) = self.secant(e, e + s, ya);
        }
        f
    }
}
