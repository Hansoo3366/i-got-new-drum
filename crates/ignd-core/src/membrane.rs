//! 고정 경계 균일 장력 원형 막의 모드.
use crate::bessel::zeros_up_to;
use crate::math::{cos, exp, jn, sin, sqrt, PI};
use crate::spec::Instrument;

/// 감쇠 γ(ω) = B0 + B1·ω² [1/s]. 추정 물성이며 실측 보정 전이다(보정은 G2).
/// B0은 공기·지지부 손실, B1은 재료 점성(Kelvin–Voigt형)을 뭉뚱그린 값이다.
pub const DAMPING_B0: f64 = 8.0;
pub const DAMPING_B1: f64 = 4.0e-7;

/// 해석해 f01 (5.1절). 모달 코드와 독립된 오라클이라 영점을 상수로 둔다.
pub fn analytic_f01_hz(i: &Instrument) -> f64 {
    const J01: f64 = 2.404_825_557_695_773;
    J01 / (2.0 * PI * i.radius_m) * sqrt(i.tension_n_per_m / i.area_density_kg_m2)
}

/// 모드 (m, n). 모양은 φ = J_m(z·r/R)·cos(m·θ), θ는 타격 방향에서 잰다.
/// 축퇴 짝인 sin 모드는 θ=0 타격점에서 0이라 여기되지 않으므로 정확히 생략할 수 있다.
#[derive(Debug, Clone)]
pub struct Mode {
    pub m: i32,
    pub n: usize,
    /// J_m의 n번째 영점
    pub zero: f64,
    pub omega: f64,
    pub gamma: f64,
    /// 모드 질량 σ∫φ²dS [kg]
    pub mass: f64,
}

impl Mode {
    /// 무차원 반지름 `rho`(= r/R), 각도 `theta`에서의 모양값
    pub fn shape(&self, rho: f64, theta: f64) -> f64 {
        jn(self.m, self.zero * rho) * cos(f64::from(self.m) * theta)
    }

    pub fn frequency_hz(&self) -> f64 {
        self.omega / (2.0 * PI)
    }
}

/// `cutoff_hz` 이하 모드 수의 바일 근사(cos 모드만). 계산 전에 비용을 가늠하는 데 쓴다.
pub fn estimated_mode_count(i: &Instrument, cutoff_hz: f64) -> usize {
    let wave_speed = sqrt(i.tension_n_per_m / i.area_density_kg_m2);
    let zero_max = 2.0 * PI * cutoff_hz * i.radius_m / wave_speed;
    (zero_max * zero_max / 8.0) as usize
}

/// `cutoff_hz` 이하의 모드를 (m, n) 고정 순서로 만든다.
pub fn modes(i: &Instrument, cutoff_hz: f64) -> Vec<Mode> {
    let wave_speed = sqrt(i.tension_n_per_m / i.area_density_kg_m2);
    let omega_per_zero = wave_speed / i.radius_m;
    let zero_max = 2.0 * PI * cutoff_hz / omega_per_zero;
    let area = PI * i.radius_m * i.radius_m;
    let mut out = Vec::new();
    let mut m = 0;
    loop {
        let zeros = zeros_up_to(m, zero_max);
        if zeros.is_empty() {
            return out;
        }
        for (k, zero) in zeros.into_iter().enumerate() {
            let omega = zero * omega_per_zero;
            let j = jn(m + 1, zero);
            let half = if m == 0 { 1.0 } else { 0.5 };
            out.push(Mode {
                m,
                n: k + 1,
                zero,
                omega,
                gamma: DAMPING_B0 + DAMPING_B1 * omega * omega,
                mass: i.area_density_kg_m2 * area * half * j * j,
            });
        }
        m += 1;
    }
}

/// 감쇠 진동자 q'' + 2γq' + ω²q = f 의 한 스텝. f가 스텝 동안 일정하면 정확하다.
#[derive(Debug, Clone)]
pub struct Stepper {
    a11: f64,
    a12: f64,
    a21: f64,
    a22: f64,
    /// 힘이 변위와 속도에 주는 계수
    pub b1: f64,
    pub b2: f64,
}

impl Stepper {
    pub fn new(omega: f64, gamma: f64, dt: f64) -> Result<Self, String> {
        if gamma >= omega {
            return Err(format!(
                "과감쇠 모드는 지원하지 않습니다: omega={omega}, gamma={gamma}"
            ));
        }
        let wd = sqrt(omega * omega - gamma * gamma);
        let e = exp(-gamma * dt);
        let (s, c) = (sin(wd * dt), cos(wd * dt));
        let a11 = e * (c + gamma / wd * s);
        let a21 = -e * omega * omega / wd * s;
        Ok(Stepper {
            a11,
            a12: e * s / wd,
            a21,
            a22: e * (c - gamma / wd * s),
            b1: (1.0 - a11) / (omega * omega),
            b2: -a21 / (omega * omega),
        })
    }

    pub fn step(&self, q: f64, v: f64, f: f64) -> (f64, f64) {
        (
            self.a11 * q + self.a12 * v + self.b1 * f,
            self.a21 * q + self.a22 * v + self.b2 * f,
        )
    }
}
