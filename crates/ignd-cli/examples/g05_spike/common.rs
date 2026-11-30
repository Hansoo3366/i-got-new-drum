//! 후보들이 공유하는 문제 설정과 1점 접촉 풀이.
use ignd_core::contact::{CONTACT_STIFFNESS, STICK_EFFECTIVE_MASS_KG};
use ignd_core::math::{sqrt, PI};
use ignd_core::spec::Instrument;

/// 추정 물성(보정 전). 코일형 와이어 한 줄을 등가 현으로 본 값이다.
pub const WIRE_LENGTH: f64 = 0.33;
pub const WIRE_DENSITY: f64 = 3.0e-3; // kg/m
pub const WIRE_TENSION: f64 = 5.0; // N
pub const WIRE_DAMPING: f64 = 20.0; // 1/s
/// 와이어 단위 길이당 접촉 강성 [N/m^2.5]. 접촉점 하나의 강성은 여기에 점 간격을 곱한다.
pub const WIRE_STIFFNESS_LINE: f64 = 2.0e8;

/// 타격점은 와이어(x축)에서 떨어진 y축 위. 문제 전체가 y축에 대칭이라 cos 모드만으로 정확하다.
pub const STRIKE_RHO: f64 = 0.3;

#[derive(Clone, Copy)]
pub struct Case {
    pub fs: f64,
    pub seconds: f64,
    pub speed: f64,
    pub wire_stiffness_scale: f64,
    pub damping: bool,
    pub wire: bool,
    pub record_energy: bool,
}

impl Case {
    pub fn base() -> Self {
        Case {
            fs: 96_000.0,
            seconds: 0.5,
            speed: 5.0,
            wire_stiffness_scale: 1.0,
            damping: true,
            wire: true,
            record_energy: false,
        }
    }
    pub fn steps(&self) -> usize {
        (self.fs * self.seconds).round() as usize
    }
}

pub fn instrument() -> Instrument {
    Instrument {
        id: "g05".into(),
        kind: "membrane.single".into(),
        radius_m: 0.1778,
        tension_n_per_m: 3000.0,
        area_density_kg_m2: 0.106,
    }
}

/// F = k·η^1.5 접촉
#[derive(Clone, Copy)]
pub struct Law(pub f64);

impl Law {
    pub fn stick() -> Self {
        Law(CONTACT_STIFFNESS)
    }
    pub fn wire(case: &Case, spacing: f64) -> Self {
        Law(WIRE_STIFFNESS_LINE * spacing * case.wire_stiffness_scale)
    }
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
    /// 이산 기울기 (V(e+s) - V(e))/s
    pub fn mean_force(self, e: f64, s: f64) -> f64 {
        if s == 0.0 || s.abs() <= 1e-9 * e.abs() {
            self.force(e + 0.5 * s)
        } else {
            (self.potential(e + s) - self.potential(e)) / s
        }
    }
    /// s = s_free - g·F(s)의 해를 힘으로 돌려준다. F가 비감소라 해는 하나다.
    pub fn solve(self, e: f64, s_free: f64, g: f64) -> f64 {
        let f_hi = self.mean_force(e, s_free);
        if f_hi <= 0.0 {
            return 0.0;
        }
        let (mut lo, mut hi) = (s_free - g * f_hi, s_free);
        let mut s = hi;
        for _ in 0..200 {
            let r = s - s_free + g * self.mean_force(e, s);
            if r > 0.0 {
                hi = s;
            } else {
                lo = s;
            }
            // 할선 대신 접선으로 뉴턴 한 걸음, 구간을 벗어나면 이분.
            let d = 1e-7 * (s.abs() + e.abs()) + 1e-300;
            let slope = (self.mean_force(e, s + d) - self.mean_force(e, s)) / d;
            let newton = s - r / (1.0 + g * slope.max(0.0));
            let next = if newton > lo && newton < hi {
                newton
            } else {
                0.5 * (lo + hi)
            };
            if next == s || (next - s).abs() <= 1e-16 * s_free.abs() {
                break;
            }
            s = next;
        }
        (s_free - s) / g
    }
}

#[derive(Clone, Default)]
pub struct Outcome {
    /// Σ u̇̇·dS의 ρ0/2π 배. 축상 1 m의 작은 음원 근사로, 들어보기와 비교용이다.
    pub pressure: Vec<f64>,
    pub energy_drift: f64,
    pub max_step_increase: f64,
    pub diverged: bool,
    pub wire_contacts: usize,
    pub peak_wire_force: f64,
    pub unconverged_steps: usize,
    pub nodes: usize,
    pub contact_points: usize,
}

pub struct EnergyMeter {
    initial: f64,
    previous: f64,
    pub drift: f64,
    pub increase: f64,
}

impl EnergyMeter {
    pub fn new(speed: f64) -> Self {
        let initial = 0.5 * STICK_EFFECTIVE_MASS_KG * speed * speed;
        EnergyMeter {
            initial,
            previous: initial,
            drift: 0.0,
            increase: 0.0,
        }
    }
    pub fn add(&mut self, e: f64) {
        // f64::max는 NaN을 무시하므로, 유한하지 않은 에너지가 합격으로 새지 않게 막는다.
        if !e.is_finite() {
            self.drift = f64::INFINITY;
            self.increase = f64::INFINITY;
            return;
        }
        self.drift = self.drift.max((e / self.initial - 1.0).abs());
        self.increase = self.increase.max((e - self.previous) / self.initial);
        self.previous = e;
    }
}

pub fn radiation_gain() -> f64 {
    ignd_core::radiation::AIR_DENSITY / (2.0 * PI)
}
