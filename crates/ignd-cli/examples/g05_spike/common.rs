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
    /// FDTD 전용. 와이어 줄 수(모달은 1줄만 지원)
    pub wires: usize,
    /// FDTD 전용. 와이어 양 끝을 막 쪽으로 밀어 넣은 거리 [m]. 0이면 간격 0에서 시작한다.
    pub preload_m: f64,
    /// 와이어 장력 [N]. 기본값은 WIRE_TENSION
    pub wire_tension: f64,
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
            wires: 1,
            preload_m: 0.0,
            wire_tension: WIRE_TENSION,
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
    /// 이산 기울기 F = (V(b) - V(a))/(b - a)와 dF/db. V = 0.4k·x^2.5에서 y = √x로 두면
    /// F = 0.4k·(y_b⁴+y_b³y_a+y_b²y_a²+y_b·y_a³+y_a⁴)/(y_a+y_b)라서 뺄셈 소거가 없다.
    fn secant(self, a: f64, b: f64, ya: f64) -> (f64, f64) {
        let c = 0.4 * self.0;
        if a > 0.0 && b > 0.0 {
            let yb = sqrt(b);
            let p = (((yb + ya) * yb + ya * ya) * yb + ya * ya * ya) * yb + ya * ya * ya * ya;
            let dp = ((4.0 * yb + 3.0 * ya) * yb + 2.0 * ya * ya) * yb + ya * ya * ya;
            let q = ya + yb;
            (c * p / q, c * (dp * q - p) / (q * q) / (2.0 * yb))
        } else if b > 0.0 {
            // a ≤ 0: V(a) = 0
            let f = c * b * b * sqrt(b) / (b - a);
            (f, (self.force(b) - f) / (b - a))
        } else if a > 0.0 {
            // b ≤ 0: V(b) = 0
            let f = c * a * a * ya / (a - b);
            (f, f / (a - b))
        } else {
            (0.0, 0.0)
        }
    }

    /// s = s_free - g·F(s)의 해를 힘으로 돌려준다. F가 비감소라 해는 하나다.
    /// s_free에서 시작하는 뉴턴이며, 구간을 벗어나면 이분한다.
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
        let mut s = s_free;
        let mut f = f_hi;
        // s의 반올림 잡음보다 작은 걸음은 의미가 없다.
        let tol = 4.0 * f64::EPSILON * (s_free.abs() + e.abs());
        for _ in 0..100 {
            let r = s - s_free + g * f;
            if r > 0.0 {
                hi = s;
            } else {
                lo = s;
            }
            let newton = s - r / (1.0 + g * slope.max(0.0));
            // 수렴했으면 멈춘다. 구간 끝에 걸린 채 이분하면 해에서 튕겨 나갔다 되돌아온다.
            if (newton - s).abs() <= tol {
                (f, _) = self.secant(e, e + newton.clamp(lo, hi), ya);
                break;
            }
            let next = if newton > lo && newton < hi {
                newton
            } else {
                0.5 * (lo + hi)
            };
            let step = (next - s).abs();
            s = next;
            (f, slope) = self.secant(e, e + s, ya);
            if step <= tol {
                break;
            }
        }
        f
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

/// 초기 에너지 대비 변화를 잰다. 예압의 정적 에너지(baseline)는 빼고, 스틱 운동에너지(scale)로 나눈다.
pub struct EnergyMeter {
    baseline: f64,
    scale: f64,
    previous: f64,
    pub drift: f64,
    pub increase: f64,
}

impl EnergyMeter {
    /// `static_energy`: 시작 시점의 정적 에너지(스틱 운동에너지 제외)
    pub fn new(speed: f64, static_energy: f64) -> Self {
        let scale = 0.5 * STICK_EFFECTIVE_MASS_KG * speed * speed;
        EnergyMeter {
            baseline: static_energy + scale,
            scale,
            previous: static_energy + scale,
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
        self.drift = self.drift.max(((e - self.baseline) / self.scale).abs());
        self.increase = self.increase.max((e - self.previous) / self.scale);
        self.previous = e;
    }
}

pub fn radiation_gain() -> f64 {
    ignd_core::radiation::AIR_DENSITY / (2.0 * PI)
}
