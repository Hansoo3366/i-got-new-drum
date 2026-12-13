//! G1: 두 막(윗막·아랫막) + 균일 압력 공기 공동 + 아랫막에 닿는 와이어. 에너지 보존형 2D FDTD.
//!
//! 좌표: 아래쪽이 +. 윗막이 +로 내려가면 공동 부피가 줄고(압력 상승), 아랫막이 +로 내려가면 는다.
//! 공기는 p = K·ΔV, K = ρc²/V0, ΔV = ∫u_b dS - ∫u_r dS로 선형이고, 도약 격자에서 정확히 보존된다.
use crate::air::{
    check_viscosity, grid, touching_cells, wall_mass, Air, AirVolume, Geometry, Grid, MicWeights,
    HEAD_HEADROOM,
};
use crate::collision::Law;
use crate::contact::{CONTACT_STIFFNESS, STICK_EFFECTIVE_MASS_KG, TIP_CONTACT_RADIUS_M};
use crate::math::{sqrt, PI};
use crate::membrane::{DAMPING_B0, DAMPING_B1};
use crate::radiation::{AIR_DENSITY, DRY_DISTANCE_M, SOUND_SPEED};

/// 추정 물성(보정 전). 코일형 와이어 한 줄을 등가 현으로 본 값이다.
#[derive(Debug, Clone, Copy)]
pub struct Wire {
    pub length_m: f64,
    pub density_kg_m: f64,
    pub tension_n: f64,
    pub damping_per_s: f64,
    /// 단위 길이당 접촉 강성 [N/m^2.5]
    pub stiffness_line: f64,
    pub count: usize,
}

impl Default for Wire {
    fn default() -> Self {
        Wire {
            length_m: 0.33,
            density_kg_m: 3.0e-3,
            tension_n: 5.0,
            damping_per_s: 20.0,
            stiffness_line: 2.0e8,
            count: 20,
        }
    }
}

/// 와이어에 덧붙는 실험용 물성(experiments/log.md "되살아남"). 전부 0이면 기본 모델과 비트 단위로 같다.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WireExtra {
    /// 굽힘 강성 EI [N·m²], 양 끝 단순 지지
    pub bending_n_m2: f64,
    /// 진동수에 따라 커지는 감쇠 σ1 [m²/s]: 2σ1 ∂t∂xx
    pub hf_damping_m2_s: f64,
    /// Hunt–Crossley 접촉 손실 χ [s/m] (반발. 접선 마찰은 아니다)
    pub contact_loss_s_m: f64,
}

/// 한 줄의 다음 변위(접촉력 제외). 굽힘과 σ1 항을 포함한다.
struct WireStep {
    /// 장력 계수 λ² = c²k²/h²
    lam: f64,
    /// 굽힘 계수 EI·k²/(ρh⁴)
    bend: f64,
    /// 2σ1·k/h²
    hf: f64,
    wb: f64,
}

impl WireStep {
    fn stable(&self) -> bool {
        self.lam + 4.0 * self.bend + 2.0 * self.hf <= 1.0
    }

    /// `ww`, `wp`는 양 끝이 0인 줄(길이 wn+2). 굽힘의 라플라시안은 끝에서 0(단순 지지).
    fn advance(&self, ww: &[f64], wp: &[f64], out: &mut [f64]) {
        let m = ww.len() - 1;
        let lap = |z: &[f64], i: usize| {
            if i == 0 || i == m {
                0.0
            } else {
                z[i - 1] + z[i + 1] - 2.0 * z[i]
            }
        };
        for i in 1..m {
            let l = lap(ww, i);
            let l4 = lap(ww, i - 1) + lap(ww, i + 1) - 2.0 * l;
            let rhs = 2.0 * ww[i] - (1.0 - self.wb) * wp[i] + self.lam * l - self.bend * l4
                + self.hf * (l - lap(wp, i));
            out[i] = rhs / (1.0 + self.wb);
        }
    }
}

/// 막에 붙인 얇은 점탄성 조각(뮤트젤). 막 위의 원판 안 노드마다 질량·스프링·댐퍼로 이어진다(실험용).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gel {
    /// 중심 (x, y) [m], 막 중심 기준
    pub center_m: [f64; 2],
    pub mass_kg: f64,
    pub area_m2: f64,
    /// 두께 방향 공진 [Hz] (K = m(2πf)²)과 감쇠비
    pub resonance_hz: f64,
    pub damping_ratio: f64,
}

/// 조각 노드의 상태와 계수
struct GelPatch {
    nodes: Vec<usize>,
    /// 노드당 질량, 강성, 댐퍼(=2ζ√(KM)) [kg, N/m, N·s/m]
    m: f64,
    kappa: f64,
    c: f64,
    /// 조각 변위 w^{n-1}, w^n, w^{n+1}
    w: [Vec<f64>; 3],
}

impl GelPatch {
    /// 원판 안의 막 노드에 조각을 나눈다. `stiffness_share`: 막 안정 여유에서 쓰는 몫(k²K(1/m + 1/M)/4의 최댓값).
    fn new(gel: &Gel, batter: &Membrane, damping: bool, k: f64) -> Result<(Self, f64), String> {
        let radius = sqrt(gel.area_m2 / PI);
        let nodes: Vec<usize> = batter
            .positions()
            .into_iter()
            .filter(|(_, x, y)| {
                let (dx, dy) = (x - gel.center_m[0], y - gel.center_m[1]);
                dx * dx + dy * dy <= radius * radius
            })
            .map(|(q, _, _)| q)
            .collect();
        if nodes.is_empty() || !(gel.mass_kg > 0.0 && gel.resonance_hz > 0.0 && gel.area_m2 > 0.0) {
            return Err("뮤트젤이 막에 닿지 않거나 값이 올바르지 않습니다".into());
        }
        let n = nodes.len() as f64;
        let m = gel.mass_kg / n;
        let w0 = 2.0 * PI * gel.resonance_hz;
        let kappa = m * w0 * w0;
        let c = if damping {
            2.0 * gel.damping_ratio * m * w0
        } else {
            0.0
        };
        let share = 0.25 * k * k * kappa * (1.0 / m + 1.0 / batter.cell);
        let zeros = vec![0.0; nodes.len()];
        Ok((
            GelPatch {
                nodes,
                m,
                kappa,
                c,
                w: [zeros.clone(), zeros.clone(), zeros],
            },
            share,
        ))
    }

    /// 막의 un을 고치고 조각의 w^{n+1}을 정한다(막에는 힘 +F, 조각에는 −F).
    fn step(&mut self, batter: &mut Membrane, k: f64) {
        let gain = batter.gain;
        let (kk, m, kappa, c) = (k * k, self.m, self.kappa, self.c);
        let half = c / (2.0 * k);
        let GelPatch { nodes, w, .. } = self;
        let [w0, w1, w2] = w;
        for (i, q) in nodes.iter().enumerate() {
            let dn = w1[i] - batter.u[*q];
            let dp = w0[i] - batter.up[*q];
            let wf = 2.0 * w1[i] - w0[i];
            let d = wf - batter.un[*q];
            let f = (kappa * dn + half * (d - dp)) / (1.0 + half * (kk / m + gain));
            batter.un[*q] += gain * f;
            w2[i] = wf - kk / m * f;
        }
    }

    fn swap(&mut self) {
        self.w.rotate_left(1);
    }

    /// ½m ẇ² + ½K d^n d^{n+1}, d = w − u (step 뒤, swap 전)
    fn energy(&self, batter: &Membrane, k: f64) -> f64 {
        let mut e = 0.0;
        for (i, q) in self.nodes.iter().enumerate() {
            let v = (self.w[2][i] - self.w[1][i]) / k;
            let d0 = self.w[1][i] - batter.u[*q];
            let d1 = self.w[2][i] - batter.un[*q];
            e += 0.5 * self.m * v * v + 0.5 * self.kappa * d0 * d1;
        }
        e
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Head {
    pub tension_n_per_m: f64,
    pub area_density_kg_m2: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Params {
    pub radius_m: f64,
    pub depth_m: f64,
    pub batter: Head,
    pub resonant: Head,
    pub wire: Wire,
    /// 와이어가 아랫막에 닿을 수 있는 상태(스트레이너 ON)인지
    pub strainer_on: bool,
    /// 공기 공동의 결합. 끄면 두 막이 독립이다(검증용).
    pub air: bool,
    pub fs: f64,
    pub seconds: f64,
    /// 타격점 r/R. y축 위(와이어와 직각 방향)에 있다.
    pub strike_rho: f64,
    pub speed_m_s: f64,
    /// 스틱 강체 유효 질량 [kg]
    pub stick_mass_kg: f64,
    /// 스틱 굽힘 모드(`STICK_MODES`)를 켠다. 실험용이며 기본은 끔.
    pub stick_bending: bool,
    /// 스틱–윗막 접촉 강성 [N/m^1.5]. 실험용이며 기본은 `CONTACT_STIFFNESS`.
    pub contact_stiffness: f64,
    /// 윗막 장력 변조 계수 η = Et/(2(1−ν²)) [N/m]. T = T0 + η⟨|∇u|²⟩. 0이면 끔(실험용).
    pub tension_modulation: f64,
    /// 윗막 격자를 잡을 때 쓰는 최대 장력 배수(T_max/T0). 1이면 기본 격자.
    pub tension_headroom: f64,
    /// 와이어 끝을 아랫막 쪽으로 밀어 넣는 깊이 [m]. 0이면 정적 이완을 하지 않는다(간격 0).
    pub wire_preload_m: f64,
    /// 줄별 간격 편차의 크기 [m]. 줄 t의 예압은 preload + spread·ξ_t.
    pub wire_gap_spread_m: f64,
    /// 줄별 장력 편차의 크기(비율).
    pub wire_tension_spread: f64,
    /// 줄 가운데가 아랫막에서 떨어진 거리 [m] (포물선 간격 −sag·4ξ(1−ξ), 끝은 0). 실험용, 기본 0.
    pub wire_sag_m: f64,
    /// 줄의 양 끝을 아랫막의 같은 노드에 붙인다(끝 변위 = 막 변위). 실험용, 기본 끔(공간에 고정).
    pub wire_ends_on_head: bool,
    /// 막 손실 (σ0 [1/s], σ1 [m²/s]): −σ0∂t + σ1∂tΔ. 진폭 감쇠는 σ0/2 + σ1k²/2. None이면 기본 B0, B1. 실험용.
    pub head_loss: Option<(f64, f64)>,
    /// 3차원 공기의 점성 손실 σ [m](`air_volume`과 함께). 실험용, 기본 0.
    pub air_viscosity_m: f64,
    /// 윗막의 한 곳에 붙인 뮤트젤. 실험용, 기본 없음(`air_volume` 필요).
    pub gel: Option<Gel>,
    /// 와이어의 실험용 손실·강성(기본 0, 연주 엔진은 지원하지 않는다).
    pub wire_extra: WireExtra,
    /// 줄별 접촉력과 와이어 역학 에너지를 기록한다(진단용).
    pub record_wires: bool,
    /// 3차원 공기(실험용). 안쪽을 켜면 균일 압력 공동을 대신한다.
    pub air_volume: Option<AirVolume>,
    pub damping: bool,
    pub record_energy: bool,
}

/// 스틱 굽힘 모드 진동수 [Hz] (Wagner 2006 실측, 5B 53 g)와 균일 막대 근사의 모드 질량 M/4 [kg].
/// 감쇠비는 추정값이다.
pub const STICK_MODES_HZ: [f64; 4] = [400.0, 1000.0, 1730.0, 2770.0];
pub const STICK_MODE_MASS_KG: f64 = 0.01325;
pub const STICK_MODE_DAMPING_RATIO: f64 = 0.01;

impl Default for Params {
    fn default() -> Self {
        Params {
            radius_m: 0.1778,
            depth_m: 0.1397,
            batter: Head {
                tension_n_per_m: 3000.0,
                area_density_kg_m2: 0.353,
            },
            resonant: Head {
                tension_n_per_m: 3000.0,
                area_density_kg_m2: 0.106,
            },
            wire: Wire::default(),
            strainer_on: true,
            air: true,
            fs: 48_000.0,
            seconds: 0.5,
            strike_rho: 0.3,
            speed_m_s: 5.0,
            stick_mass_kg: STICK_EFFECTIVE_MASS_KG,
            stick_bending: false,
            contact_stiffness: CONTACT_STIFFNESS,
            tension_modulation: 0.0,
            tension_headroom: 1.0,
            wire_preload_m: 0.0,
            wire_gap_spread_m: 0.0,
            wire_tension_spread: 0.0,
            wire_sag_m: 0.0,
            wire_ends_on_head: false,
            head_loss: None,
            air_viscosity_m: 0.0,
            gel: None,
            wire_extra: WireExtra::default(),
            record_wires: false,
            air_volume: None,
            damping: true,
            record_energy: false,
        }
    }
}

/// 공기 강성 K = ρc²/V0 [Pa/m^3]
pub fn air_stiffness(p: &Params) -> f64 {
    AIR_DENSITY * SOUND_SPEED * SOUND_SPEED / (PI * p.radius_m * p.radius_m * p.depth_m)
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    /// 축상 1 m의 Dry 음압(윗막 + 아랫막)
    pub pressure: Vec<f64>,
    /// 윗막, 아랫막 각각의 축상 기여(진단용)
    pub batter_pressure: Vec<f64>,
    pub resonant_pressure: Vec<f64>,
    /// `simulate_with`에 준 관측점별 음압(윗막 + 아랫막)
    pub probes: Vec<Vec<f64>>,
    /// `simulate_with_mics`에 준 점별 3차원 공기장의 압력 [Pa]
    pub mics: Vec<Vec<f64>>,
    /// 윗막의 부피 변위 ∫u dS (진동수 진단용)
    pub batter_volume: Vec<f64>,
    pub resonant_volume: Vec<f64>,
    /// 스틱–윗막 접촉력 [N]
    pub strike_force: Vec<f64>,
    /// 와이어 20줄의 접촉력 합 [N]
    pub wire_force: Vec<f64>,
    /// `record_wires`: 스텝마다 줄 순서로 이어 붙인 줄별 접촉력 [N]
    pub strand_force: Vec<f64>,
    /// `record_wires`: 와이어 운동 + 장력 + 굽힘 에너지 [J] (접촉 퍼텐셜 제외)
    pub wire_energy: Vec<f64>,
    pub energy_drift: f64,
    pub max_step_increase: f64,
    pub diverged: bool,
    /// 스트레이너 레버가 한 일 [J] (연주 시뮬레이션에서만)
    pub lever_work_j: f64,
    /// 장력 변조가 격자 여유를 넘거나 음의 장력이 나온 스텝 수(0이 아니면 결과를 믿지 말 것)
    pub tension_overrun: usize,
    pub peak_tension_ratio: f64,
    pub wire_contacts: usize,
    pub peak_wire_force: f64,
    pub batter_nodes: usize,
    pub resonant_nodes: usize,
    pub contact_points: usize,
}

pub(crate) struct Ring {
    /// 시작 지연 이후 4탭의 계수(음압 기여)
    delay: usize,
    taps: [f64; 4],
}

impl Ring {
    /// 거리 s의 점원: 지연을 3차 라그랑주 4탭으로 나눈다. lag[i]는 지연 base + 1 - i.
    /// 첫 탭의 지연 base - 2가 음수(소리가 2스텝 안에 닿는 거리)면 인과적이지 않아 거부한다.
    fn at(s: f64, gain: f64, k: f64) -> Result<Ring, String> {
        let d = s / SOUND_SPEED / k;
        let base = d.ceil();
        if !(base >= 2.0 && base.is_finite()) {
            return Err(format!(
                "관측점이 막 노드에 너무 가깝습니다: 거리 {s} m는 소리가 두 스텝 안에 닿습니다"
            ));
        }
        let mu = base - d;
        let lag = [
            -mu * (mu - 1.0) * (mu - 2.0) / 6.0,
            (mu + 1.0) * (mu - 1.0) * (mu - 2.0) / 2.0,
            -(mu + 1.0) * mu * (mu - 2.0) / 2.0,
            (mu + 1.0) * mu * (mu - 1.0) / 6.0,
        ];
        let mut taps = [0.0; 4];
        for (i, l) in lag.iter().enumerate() {
            taps[3 - i] = gain / s * l;
        }
        Ok(Ring {
            delay: base as usize - 2,
            taps,
        })
    }
}

pub(crate) struct Membrane {
    pub(crate) n: usize,
    pub(crate) half: usize,
    pub(crate) h: f64,
    pub(crate) spans: Vec<(usize, usize)>,
    pub(crate) u: Vec<f64>,
    pub(crate) up: Vec<f64>,
    pub(crate) un: Vec<f64>,
    pub(crate) cell: f64,
    pub(crate) a: f64,
    pub(crate) b0k: f64,
    pub(crate) lam: f64,
    pub(crate) dam: f64,
    /// 노드당 힘 1 N이 다음 변위에 주는 양
    pub(crate) gain: f64,
    rings: Vec<Ring>,
    /// 행 우선 순회에서 각 노드가 속한 고리 번호
    ring_of: Vec<u32>,
    /// 고리별 변위 합: 이번, 한 스텝 전, 두 스텝 전
    ring_sum: [Vec<f64>; 3],
    pub(crate) volume: f64,
    pub(crate) volume_prev: f64,
}

impl Membrane {
    /// `headroom`: 장력이 T0의 몇 배까지 커져도 격자가 안정하도록 잡을지(1이면 기본 격자).
    /// 격자 칸이 반지름보다 커서 한 칸도 생기지 않으면(장력이 아주 크거나 면밀도가 아주 작을 때) 거부한다.
    pub(crate) fn new(
        head: &Head,
        radius: f64,
        k: f64,
        damping: bool,
        headroom: f64,
    ) -> Result<Self, String> {
        let c2 = head.tension_n_per_m / head.area_density_kg_m2;
        let (b0, b1) = if damping {
            (DAMPING_B0, DAMPING_B1)
        } else {
            (0.0, 0.0)
        };
        // 안정 조건 k²c²λ/4 + k·B1·c²λ ≤ 1, λ_max = 8/h² (감쇠 유무와 무관하게 같은 격자)
        let h_min = sqrt(headroom * c2 * k * k * (2.0 + 8.0 * DAMPING_B1 / k));
        let half = (radius / (h_min * 1.001)).floor() as usize;
        if half == 0 {
            return Err(format!(
                "막 격자 칸({h_min} m)이 반지름({radius} m)보다 커서 격자가 생기지 않습니다. 장력을 줄이거나 면밀도를 늘리세요"
            ));
        }
        let h = radius / half as f64;
        let n = 2 * half + 1;
        let inside = |i: usize, j: usize| {
            let (a, b) = (i as f64 - half as f64, j as f64 - half as f64);
            a * a + b * b < (half * half) as f64
        };
        let spans = (0..n)
            .map(|j| {
                let a = (0..n).find(|i| inside(*i, j)).unwrap_or(0);
                let b = (0..n).rev().find(|i| inside(*i, j)).map_or(0, |i| i + 1);
                (a, b)
            })
            .collect();
        let cell = head.area_density_kg_m2 * h * h;
        let a = 1.0 / (1.0 + b0 * k);
        Ok(Membrane {
            n,
            half,
            h,
            spans,
            u: vec![0.0; n * n],
            up: vec![0.0; n * n],
            un: vec![0.0; n * n],
            cell,
            a,
            b0k: b0 * k,
            lam: c2 * k * k / (h * h),
            dam: 2.0 * b1 * c2 * k / (h * h),
            gain: a * k * k / cell,
            rings: Vec::new(),
            ring_of: Vec::new(),
            ring_sum: [Vec::new(), Vec::new(), Vec::new()],
            volume: 0.0,
            volume_prev: 0.0,
        })
    }

    /// 격자를 그대로 두고 손실을 (B0, B1)로 바꾼다. `add_mass`보다 먼저 부른다.
    pub(crate) fn set_loss(&mut self, b0: f64, b1: f64, k: f64) {
        let c2 = self.lam * self.h * self.h / (k * k);
        self.a = 1.0 / (1.0 + b0 * k);
        self.b0k = b0 * k;
        self.dam = 2.0 * b1 * c2 * k / (self.h * self.h);
        self.gain = self.a * k * k / self.cell;
    }

    /// 격자를 그대로 두고 면밀도를 `extra` [kg/m²] 늘린다.
    /// 면밀도에 `extra` [kg/m²]의 공기 질량을 더한다. 막 재질의 손실력(B0·B1 항)은 막 질량의 것이라
    /// 그대로 두므로, 질량으로 나눈 계수(λ, B1 항, B0 항)가 모두 ratio로 나뉜다(cell·b0k 불변).
    pub(crate) fn add_mass(&mut self, extra: f64) {
        let ratio = 1.0 + extra * self.h * self.h / self.cell;
        self.cell *= ratio;
        self.lam /= ratio;
        self.dam /= ratio;
        self.b0k /= ratio;
        let a = 1.0 / (1.0 + self.b0k);
        self.gain = self.gain / ratio * (a / self.a);
        self.a = a;
    }

    pub(crate) fn nodes(&self) -> usize {
        self.spans.iter().map(|(a, b)| b - a).sum()
    }

    /// 모든 노드의 (번호, x, y). 중심이 원점이다.
    pub(crate) fn positions(&self) -> Vec<(usize, f64, f64)> {
        let mut out = Vec::with_capacity(self.nodes());
        for (j, (s, e)) in self.spans.iter().enumerate() {
            for i in *s..*e {
                out.push((
                    j * self.n + i,
                    (i as f64 - self.half as f64) * self.h,
                    (j as f64 - self.half as f64) * self.h,
                ));
            }
        }
        out
    }

    /// 축상 거리 z에서 각 노드까지의 지연을 3차 라그랑주 4탭으로 나눈 고리.
    /// 같은 거리(i²+j²)의 노드는 한 고리로 묶는다.
    pub(crate) fn build_rings(&mut self, z: f64, sign: f64, k: f64) -> Result<(), String> {
        let mut classes: Vec<usize> = Vec::new();
        let mut index = vec![usize::MAX; 2 * self.half * self.half + 1];
        for (j, (s, e)) in self.spans.iter().enumerate() {
            for i in *s..*e {
                let (a, b) = (i.abs_diff(self.half), j.abs_diff(self.half));
                let r2 = a * a + b * b;
                if index[r2] == usize::MAX {
                    index[r2] = classes.len();
                    classes.push(r2);
                }
                self.ring_of.push(index[r2] as u32);
            }
        }
        // 부호: 바깥으로 움직이면 양의 음압. 가속도는 스텝 중앙 값이 아니라 해당 시각의 값이다.
        let gain = sign * AIR_DENSITY / (2.0 * PI) * self.h * self.h;
        self.rings = classes
            .into_iter()
            .map(|r2| {
                let rho = sqrt(r2 as f64) * self.h;
                let s = sqrt(z * z + rho * rho);
                Ring::at(s, gain, k)
            })
            .collect::<Result<_, _>>()?;
        let count = self.rings.len();
        self.ring_sum = [vec![0.0; count], vec![0.0; count], vec![0.0; count]];
        Ok(())
    }

    /// 관측점(막 중심 기준 x, y와 막 위 높이 z)에서 노드별 지연과 4탭. 고리로 묶을 수 없어 노드마다 계산한다.
    fn probe_taps(&self, at: [f64; 3], sign: f64, k: f64) -> Result<Vec<Ring>, String> {
        let gain = sign * AIR_DENSITY / (2.0 * PI) * self.h * self.h;
        let mut out = Vec::with_capacity(self.nodes());
        for (j, (s, e)) in self.spans.iter().enumerate() {
            let dy = at[1] - (j as f64 - self.half as f64) * self.h;
            for i in *s..*e {
                let dx = at[0] - (i as f64 - self.half as f64) * self.h;
                let r = sqrt(dx * dx + dy * dy + at[2] * at[2]);
                out.push(Ring::at(r, gain, k)?);
            }
        }
        Ok(out)
    }

    /// 이 스텝의 노드별 가속도를 관측점 음압에 싣는다. `advance` 뒤에 부른다(un은 두 스텝 전 값).
    fn radiate_probe(&self, taps: &[Ring], step: usize, k: f64, out: &mut [f64]) {
        let inv = 1.0 / (k * k);
        let mut at = 0;
        for (j, (s, e)) in self.spans.iter().enumerate() {
            for p in j * self.n + s..j * self.n + e {
                let acc = (self.u[p] - 2.0 * self.up[p] + self.un[p]) * inv;
                let ring = &taps[at];
                at += 1;
                for (t, w) in ring.taps.iter().enumerate() {
                    if let Some(o) = out.get_mut(step + ring.delay + t) {
                        *o += acc * w;
                    }
                }
            }
        }
    }

    pub(crate) fn predict(&mut self) {
        let n = self.n;
        let (a, b0k, lam, dam) = (self.a, self.b0k, self.lam, self.dam);
        for j in 1..n - 1 {
            let (s, e) = self.spans[j];
            if e <= s {
                continue;
            }
            let len = e - s;
            let r = j * n + s;
            let u = &self.u;
            let up = &self.up;
            let (uc, ul, ur) = (
                &u[r..r + len],
                &u[r - 1..r - 1 + len],
                &u[r + 1..r + 1 + len],
            );
            let (ud, uu) = (&u[r - n..r - n + len], &u[r + n..r + n + len]);
            let (pc, pl, pr) = (
                &up[r..r + len],
                &up[r - 1..r - 1 + len],
                &up[r + 1..r + 1 + len],
            );
            let (pd, pu) = (&up[r - n..r - n + len], &up[r + n..r + n + len]);
            let o = &mut self.un[r..r + len];
            for i in 0..len {
                let lu = ul[i] + ur[i] + ud[i] + uu[i] - 4.0 * uc[i];
                let lp = pl[i] + pr[i] + pd[i] + pu[i] - 4.0 * pc[i];
                o[i] = a * (2.0 * uc[i] - (1.0 - b0k) * pc[i] + lam * lu + dam * (lu - lp));
            }
        }
    }

    /// 모든 노드에 같은 압력(노드당 힘 f_node)을 더한다.
    pub(crate) fn push_uniform(&mut self, f_node: f64) {
        let d = self.gain * f_node;
        for j in 0..self.n {
            let (s, e) = self.spans[j];
            for v in &mut self.un[j * self.n + s..j * self.n + e] {
                *v += d;
            }
        }
    }

    pub(crate) fn node_sum(&self, z: &[f64]) -> f64 {
        let mut lanes = [0.0f64; 8];
        for (j, (s, e)) in self.spans.iter().enumerate() {
            let (chunks, rest) = z[j * self.n + s..j * self.n + e].as_chunks::<8>();
            for c in chunks {
                for (l, v) in lanes.iter_mut().zip(c) {
                    *l += v;
                }
            }
            for v in rest {
                lanes[0] += v;
            }
        }
        let mut sum = 0.0;
        for l in lanes {
            sum += l;
        }
        sum * self.h * self.h
    }

    pub(crate) fn kinetic_and_potential(&self, c2: f64, b1: f64, k: f64) -> f64 {
        let (mut kin, mut pot, mut cor) = (0.0, 0.0, 0.0);
        let n = self.n;
        for j in 1..n - 1 {
            let (s, e) = self.spans[j];
            for p in j * n + s..j * n + e {
                let v = (self.un[p] - self.u[p]) / k;
                kin += 0.5 * v * v;
                let lap = |z: &[f64]| 4.0 * z[p] - z[p - 1] - z[p + 1] - z[p - n] - z[p + n];
                let (ln, lo) = (lap(&self.un), lap(&self.u));
                pot += 0.5 * c2 / (self.h * self.h) * self.u[p] * ln;
                cor -= 0.5 * k * b1 * c2 / (self.h * self.h) * v * (ln - lo) / k;
            }
        }
        self.cell * (kin + pot + cor)
    }

    /// Berger형 장력 변조. 이번 스텝의 nodewise Laplacian(lu)을 쓴 합을 돌려준다.
    /// (Q2 = Σlu², P* = -Σ u*·lu, P_prev = -Σ u^{n-1}·lu). u*는 un의 현재 값이다.
    fn berger_sums(&self) -> (f64, f64, f64) {
        let n = self.n;
        let (mut q2, mut pn, mut pp) = (0.0, 0.0, 0.0);
        for j in 1..n - 1 {
            let (s, e) = self.spans[j];
            for p in j * n + s..j * n + e {
                let lu =
                    self.u[p - 1] + self.u[p + 1] + self.u[p - n] + self.u[p + n] - 4.0 * self.u[p];
                q2 += lu * lu;
                pn -= self.un[p] * lu;
                pp -= self.up[p] * lu;
            }
        }
        (q2, pn, pp)
    }

    /// 노드별 lu에 β·s를 곱해 un에 더한다.
    fn berger_apply(&mut self, beta_s: f64) {
        let n = self.n;
        for j in 1..n - 1 {
            let (s, e) = self.spans[j];
            for p in j * n + s..j * n + e {
                let lu =
                    self.u[p - 1] + self.u[p + 1] + self.u[p - n] + self.u[p + n] - 4.0 * self.u[p];
                self.un[p] += beta_s * lu;
            }
        }
    }

    /// -Σ un·lu(u): 장력 변조의 (1/2) P_+ 정의에 쓰는 쌍선형 값
    fn berger_pair(&self) -> f64 {
        let n = self.n;
        let mut p_plus = 0.0;
        for j in 1..n - 1 {
            let (s, e) = self.spans[j];
            for p in j * n + s..j * n + e {
                let lu =
                    self.u[p - 1] + self.u[p + 1] + self.u[p - n] + self.u[p + n] - 4.0 * self.u[p];
                p_plus -= self.un[p] * lu;
            }
        }
        p_plus
    }

    pub(crate) fn advance(&mut self) {
        std::mem::swap(&mut self.up, &mut self.u);
        std::mem::swap(&mut self.u, &mut self.un);
        self.volume_prev = self.volume;
        self.volume = self.node_sum(&self.u);
    }

    /// 정지한 초기 변위에서 시작할 때 첫 가속도가 0이 되도록 고리 합을 채운다.
    pub(crate) fn prime_rings(&mut self) {
        let mut sum = vec![0.0; self.rings.len()];
        let mut at = 0;
        for (j, (s, e)) in self.spans.iter().enumerate() {
            for v in &self.u[j * self.n + s..j * self.n + e] {
                sum[self.ring_of[at] as usize] += v;
                at += 1;
            }
        }
        for k in &mut self.ring_sum {
            k.copy_from_slice(&sum);
        }
    }

    /// 이 스텝의 가속도를 고리별로 더해 음압 버퍼의 미래 위치에 나눠 싣는다.
    /// 고리 합의 2차 차분이 가속도 합과 같으므로 노드는 한 번만 읽는다.
    pub(crate) fn radiate(&mut self, step: usize, k: f64, out: &mut [f64]) {
        self.ring_sum.rotate_right(1);
        let [now, before, oldest] = &mut self.ring_sum;
        now.fill(0.0);
        let mut at = 0;
        for (j, (s, e)) in self.spans.iter().enumerate() {
            for v in &self.u[j * self.n + s..j * self.n + e] {
                now[self.ring_of[at] as usize] += v;
                at += 1;
            }
        }
        let inv = 1.0 / (k * k);
        for (r, ring) in self.rings.iter().enumerate() {
            let acc = (now[r] - 2.0 * before[r] + oldest[r]) * inv;
            for (t, w) in ring.taps.iter().enumerate() {
                if let Some(o) = out.get_mut(step + ring.delay + t) {
                    *o += acc * w;
                }
            }
        }
    }
}

/// 한 줄의 운동 + 장력 + 굽힘 에너지. `hf`는 후진 차분 감쇠가 질량에 주는 보정이다.
fn wire_energy(ww: &[f64], wx: &[f64], wcell: f64, lam: f64, bend: f64, hf: f64, k: f64) -> f64 {
    let m = ww.len() - 1;
    let unit = wcell / (k * k);
    let mut e = 0.0;
    let mut lap_now = 0.0;
    let mut lap_next = 0.0;
    for i in 0..m {
        let (dn, dx) = (ww[i + 1] - ww[i], wx[i + 1] - wx[i]);
        // 후진 차분 σ1은 질량을 (1 + hf/2·δxx)로 바꾼다.
        let dv = dx - dn;
        e += 0.5 * unit * (lam * dn * dx - 0.5 * hf * dv * dv);
        if i > 0 {
            let v = wx[i] - ww[i];
            e += 0.5 * unit * (v * v + bend * (dn - lap_now) * (dx - lap_next));
        }
        (lap_now, lap_next) = (dn, dx);
    }
    e
}

/// 굽힘 모드의 도약 계수 (1/(1+ζωk), (ωk)²)
fn mode_coefficients(hz: f64, k: f64, damping: bool) -> (f64, f64) {
    let w = 2.0 * PI * hz;
    let z = if damping {
        STICK_MODE_DAMPING_RATIO * w * k
    } else {
        0.0
    };
    (1.0 / (1.0 + z), w * w * k * k)
}

/// 문헌의 손실 (σ0, σ1)을 진폭 감쇠율 γ = B0 + B1·ω²의 (B0, B1)로 바꾼다(ω² = c²k²).
pub fn head_loss_rates(head: &Head, (s0, s1): (f64, f64)) -> (f64, f64) {
    (
        0.5 * s0,
        s1 * head.area_density_kg_m2 / (2.0 * head.tension_n_per_m),
    )
}

/// 줄의 노드 c(1..=nodes)의 간격 [m]: 예압 − 포물선 처짐. 끝(c = 0, nodes + 1)에서 처짐은 0이다.
pub fn gap_at(c: usize, nodes: usize, preload_m: f64, sag_m: f64) -> f64 {
    let xi = c as f64 / (nodes + 1) as f64;
    preload_m - sag_m * 4.0 * xi * (1.0 - xi)
}

/// 두 막(손실·반 칸 질량·방사 고리까지)과 에너지에 쓰는 B1. 한 타 솔버와 연주 엔진이 같이 쓴다.
pub(crate) struct Heads {
    pub(crate) batter: Membrane,
    pub(crate) resonant: Membrane,
    pub(crate) b1b: f64,
    pub(crate) b1r: f64,
    pub(crate) extra_mass: f64,
}

pub(crate) fn setup_heads(p: &Params, k: f64) -> Result<Heads, String> {
    let room = if p.air_volume.is_some() {
        HEAD_HEADROOM
    } else {
        1.0
    };
    let mut batter = Membrane::new(
        &p.batter,
        p.radius_m,
        k,
        p.damping,
        p.tension_headroom * room,
    )?;
    let mut resonant = Membrane::new(&p.resonant, p.radius_m, k, p.damping, room)?;
    let (mut b1b, mut b1r) = if p.damping {
        (DAMPING_B1, DAMPING_B1)
    } else {
        (0.0, 0.0)
    };
    if let Some((s0, s1)) = p.head_loss {
        let (lb, lr) = (
            head_loss_rates(&p.batter, (s0, s1)),
            head_loss_rates(&p.resonant, (s0, s1)),
        );
        if !(s0 >= 0.0 && s1 >= 0.0) || lb.1 > DAMPING_B1 || lr.1 > DAMPING_B1 {
            return Err(
                "막 손실은 0 이상, B1 기본값 이하여야 합니다(격자가 그 값에 맞춰져 있음)".into(),
            );
        }
        if p.damping {
            (b1b, b1r) = (lb.1, lr.1);
            batter.set_loss(lb.0, lb.1, k);
            resonant.set_loss(lr.0, lr.1, k);
        }
    }
    let mut extra_mass = 0.0;
    if let Some(cfg) = p.air_volume {
        extra_mass = wall_mass(&cfg, p.depth_m, k)?;
        if extra_mass != 0.0 && p.tension_modulation != 0.0 {
            return Err("공기 질량 보정과 장력 변조는 함께 쓸 수 없습니다".into());
        }
        if extra_mass != 0.0 {
            batter.add_mass(extra_mass);
            resonant.add_mass(extra_mass);
        }
    }
    batter.build_rings(DRY_DISTANCE_M, -1.0, k)?;
    resonant.build_rings(DRY_DISTANCE_M + p.depth_m, 1.0, k)?;
    Ok(Heads {
        batter,
        resonant,
        b1b,
        b1r,
        extra_mass,
    })
}

/// 마이크 한 점의 칸 8개와 가중치
pub(crate) type MicCells = MicWeights;

/// 3차원 공기를 막·점성·마이크와 함께 세울 수 있는지 메모리를 잡지 않고 확인하고 격자 치수를 돌려준다.
/// `setup_air`와 명세 검사가 같이 쓴다(검사를 통과한 명세가 렌더에서 실패하지 않도록).
pub(crate) fn check_air(
    p: &Params,
    k: f64,
    gel_share: f64,
    mics: &[[f64; 3]],
) -> Result<Option<Grid>, String> {
    match p.air_volume {
        Some(cfg) if cfg.inside || cfg.outside => {
            // 막에 붙는 공기 한 층(켜진 쪽마다)의 강성이 막의 안정 여유를 넘으면 안 된다.
            let (inner, outer) = touching_cells(&cfg, p.depth_m, k)?;
            let mut inverse = 0.0;
            if cfg.inside {
                inverse += 1.0 / inner;
            }
            if cfg.outside {
                inverse += 1.0 / outer;
            }
            let layer = AIR_DENSITY * SOUND_SPEED * SOUND_SPEED * k * k * inverse / 4.0;
            let light = p
                .batter
                .area_density_kg_m2
                .min(p.resonant.area_density_kg_m2);
            if layer / light + gel_share > HEAD_HEADROOM - 1.0 {
                return Err("막이 가벼워 3차원 공기와 안정하게 결합할 수 없습니다".into());
            }
            let g = grid(&cfg, p.radius_m, p.depth_m, k)?;
            check_viscosity(&cfg, g.h, k, p.air_viscosity_m)?;
            for at in mics {
                g.mic(&cfg, *at, p.depth_m)?;
            }
            Ok(Some(g))
        }
        _ if !mics.is_empty() => Err("마이크는 3차원 공기에서만 쓸 수 있습니다".into()),
        _ if p.air_viscosity_m != 0.0 => Err("공기 점성은 3차원 공기에서만 쓸 수 있습니다".into()),
        _ => Ok(None),
    }
}

/// 3차원 공기(점성 포함)와 마이크의 칸. 공기가 없으면 마이크와 점성을 거부한다.
pub(crate) fn setup_air(
    p: &Params,
    batter: &Membrane,
    resonant: &Membrane,
    k: f64,
    gel_share: f64,
    mics: &[[f64; 3]],
) -> Result<(Option<Air>, Vec<MicCells>), String> {
    let Some(cfg) = check_air(p, k, gel_share, mics)?.and(p.air_volume) else {
        return Ok((None, Vec::new()));
    };
    let (bn, rn) = (batter.positions(), resonant.positions());
    let g = Geometry {
        radius: p.radius_m,
        depth: p.depth_m,
        batter: (&bn, batter.h * batter.h),
        resonant: (&rn, resonant.h * resonant.h),
    };
    let mut a = Air::new(cfg, &g, k, p.record_energy)?;
    a.set_viscosity(p.air_viscosity_m)?;
    let mic_cells = mics
        .iter()
        .map(|at| a.mic(*at, p.depth_m))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((Some(a), mic_cells))
}

pub fn simulate(p: &Params) -> Result<Output, String> {
    simulate_with(p, &[])
}

/// 관측점은 윗막 중심 기준 (x, y, 윗막 위 높이 z) [m]. 아랫막까지의 거리에는 깊이를 더한다.
pub fn simulate_with(p: &Params, probes: &[[f64; 3]]) -> Result<Output, String> {
    run(p, probes, None, &[])
}

/// 3차원 바깥 공기(`air_volume`)의 압력을 점마다 기록한다(실험용). 점은 윗막 중심 기준 (x, y, 윗막 위 높이 z) [m].
pub fn simulate_with_mics(p: &Params, mics: &[[f64; 3]]) -> Result<Output, String> {
    run(p, &[], None, mics)
}

/// 스틱 접촉 대신 정해진 힘 F(t) [N]을 윗막의 팁 원판에 가한다(실험용). 에너지 기록은 지원하지 않는다.
pub fn simulate_forced(p: &Params, force: &[f64]) -> Result<Output, String> {
    if p.record_energy {
        return Err("정해진 힘에서는 에너지를 기록하지 않습니다".into());
    }
    run(p, &[], Some(force), &[])
}

fn run(
    p: &Params,
    probes: &[[f64; 3]],
    forced: Option<&[f64]>,
    mics: &[[f64; 3]],
) -> Result<Output, String> {
    let k = 1.0 / p.fs;
    let steps = (p.seconds * p.fs).round() as usize;
    let Heads {
        mut batter,
        mut resonant,
        b1b,
        b1r,
        extra_mass,
    } = setup_heads(p, k)?;
    let probe_taps: Vec<(Vec<Ring>, Vec<Ring>)> = probes
        .iter()
        .map(|q| {
            Ok((
                batter.probe_taps(*q, -1.0, k)?,
                resonant.probe_taps([q[0], q[1], q[2] + p.depth_m], 1.0, k)?,
            ))
        })
        .collect::<Result<_, String>>()?;
    let c2b = p.batter.tension_n_per_m / (p.batter.area_density_kg_m2 + extra_mass);
    let c2r = p.resonant.tension_n_per_m / (p.resonant.area_density_kg_m2 + extra_mass);

    // 와이어: 아랫막 격자의 한 행에 한 줄
    let w = &p.wire;
    let (h, n, half) = (resonant.h, resonant.n, resonant.half);
    let strands = if p.strainer_on { w.count } else { 0 };
    let reach = (0.5 * w.length_m / h).floor() as usize;
    if strands > 0 && (reach < 2 || reach > half || strands / 2 > half / 2) {
        return Err("와이어가 막 격자에 들어가지 않습니다".into());
    }
    let wn = if strands > 0 { 2 * reach - 1 } else { 0 };
    let stride = wn + 2;
    let row_of = |t: usize| half + t - strands / 2;
    let col_of = |i: usize| half + 1 + i - reach;
    for t in 0..strands {
        let (s, e) = resonant.spans[row_of(t)];
        if col_of(0) < s || col_of(wn - 1) >= e {
            return Err("와이어가 막 밖으로 나갑니다".into());
        }
    }
    let wb = if p.damping { w.damping_per_s * k } else { 0.0 };
    // 줄별 예압(간격)과 장력. 난수가 아니라 고정 수열이다.
    let sequence = |t: usize, ratio: f64| {
        let x = (t as f64 + 1.0) * ratio;
        2.0 * (x - x.floor()) - 1.0
    };
    let preload: Vec<f64> = (0..strands)
        .map(|t| p.wire_preload_m + p.wire_gap_spread_m * sequence(t, 0.618_033_988_749_894_9))
        .collect();
    // 노드별 간격: 예압 − 처짐
    let mut gap = vec![0.0; stride * strands];
    for (i, g) in gap.iter_mut().enumerate() {
        let (t, c) = (i / stride, i % stride);
        if c >= 1 && c <= wn {
            *g = gap_at(c, wn, preload[t], p.wire_sag_m);
        }
    }
    let wlam: Vec<f64> = (0..strands)
        .map(|t| {
            let tension =
                w.tension_n * (1.0 + p.wire_tension_spread * sequence(t, 0.754_877_666_246_692_8));
            tension / w.density_kg_m * k * k / (h * h)
        })
        .collect();
    if let Some(l) = wlam.iter().copied().reduce(f64::max) {
        if l > 1.0 {
            return Err(format!("와이어 CFL 위반: λ² = {l}"));
        }
    }
    let wcell = w.density_kg_m * h;
    let extra = p.wire_extra;
    let has_extra = extra != WireExtra::default();
    if has_extra && gap.iter().any(|d| *d != 0.0) {
        return Err("와이어 실험 물성은 예압과 함께 쓸 수 없습니다".into());
    }
    let bend = extra.bending_n_m2 / w.density_kg_m * k * k / (h * h * h * h);
    let sigma1 = if p.damping {
        extra.hf_damping_m2_s
    } else {
        0.0
    };
    let chi = if p.damping {
        extra.contact_loss_s_m
    } else {
        0.0
    };
    let hf = 2.0 * sigma1 * k / (h * h);
    let wire_steps: Vec<WireStep> = wlam
        .iter()
        .map(|lam| WireStep {
            lam: *lam,
            bend,
            hf,
            wb,
        })
        .collect();
    if wire_steps.iter().any(|s| !s.stable()) {
        return Err("와이어 CFL 위반(굽힘·감쇠 포함)".into());
    }
    let gw = k * k / wcell / (1.0 + wb);
    let law_w = Law(w.stiffness_line * h);
    let law_s = Law(p.contact_stiffness);
    let (mut wp, mut ww, mut wx) = (
        vec![0.0; stride * strands],
        vec![0.0; stride * strands],
        vec![0.0; stride * strands],
    );

    // 예압이 있으면 강한 감쇠로 정지할 때까지 이완한 정적 평형에서 시작한다(본 계산과 같은 접촉식, 공기 압력 0).
    let has_preload = gap.iter().any(|d| *d != 0.0);
    // 끝 부착: 끝 노드의 (왼쪽, 오른쪽) 막 노드. 예압·편차·추가 물성·기록과는 함께 쓸 수 없다(순수한 틈은 된다).
    let pressed = preload.iter().any(|d| *d != 0.0);
    let ends: Vec<(usize, usize)> = if p.wire_ends_on_head && strands > 0 {
        if pressed || p.wire_sag_m < 0.0 || has_extra || p.record_wires {
            return Err("와이어 끝 부착은 예압·추가 물성·기록과 함께 쓸 수 없습니다".into());
        }
        let mut v = Vec::with_capacity(strands);
        for t in 0..strands {
            let (s, e) = resonant.spans[row_of(t)];
            if half < reach + s || half + reach >= e {
                return Err("와이어 끝이 막 밖입니다".into());
            }
            let row = row_of(t) * n;
            v.push((row + half - reach, row + half + reach));
        }
        v
    } else {
        Vec::new()
    };
    let mut static_dv = 0.0;
    let mut static_energy = 0.0;
    if strands > 0 && has_preload {
        let (bm, bw) = (1500.0, 400.0);
        let (am, aw) = (1.0 / (1.0 + bm * k), 1.0 / (1.0 + bw * k));
        let lam_r = resonant.lam;
        let (gmr, gwr) = (am * k * k / resonant.cell, aw * k * k / wcell);
        let mut settled = false;
        for _ in 0..(3.0 * p.fs) as usize {
            let mut speed_max = 0.0f64;
            for j in 1..n - 1 {
                let (s, e) = resonant.spans[j];
                for q in j * n + s..j * n + e {
                    let lu = resonant.u[q - 1]
                        + resonant.u[q + 1]
                        + resonant.u[q - n]
                        + resonant.u[q + n]
                        - 4.0 * resonant.u[q];
                    resonant.un[q] =
                        am * (2.0 * resonant.u[q] - (1.0 - bm * k) * resonant.up[q] + lam_r * lu);
                }
            }
            for (t, lam) in wlam.iter().enumerate() {
                let r = t * stride;
                for c in 1..=wn {
                    let i = r + c;
                    let lw = ww[i - 1] + ww[i + 1] - 2.0 * ww[i];
                    wx[i] = aw * (2.0 * ww[i] - (1.0 - bw * k) * wp[i] + *lam * lw);
                }
                for c in 1..=wn {
                    let i = r + c;
                    let node = row_of(t) * n + col_of(c - 1);
                    let e = resonant.up[node] - wp[i] + gap[i];
                    let s = resonant.un[node] - wx[i] + gap[i] - e;
                    let f = law_w.solve(e, s, gmr + gwr);
                    resonant.un[node] -= gmr * f;
                    wx[i] += gwr * f;
                    speed_max = speed_max.max((wx[i] - ww[i]).abs() / k);
                }
            }
            for q in 0..resonant.un.len() {
                speed_max = speed_max.max((resonant.un[q] - resonant.u[q]).abs() / k);
            }
            std::mem::swap(&mut resonant.up, &mut resonant.u);
            std::mem::swap(&mut resonant.u, &mut resonant.un);
            std::mem::swap(&mut wp, &mut ww);
            std::mem::swap(&mut ww, &mut wx);
            if speed_max < 1e-9 {
                settled = true;
                break;
            }
        }
        if !settled {
            return Err("예압의 정적 평형이 3 s 안에 수렴하지 않았습니다".into());
        }
        resonant.up.copy_from_slice(&resonant.u);
        resonant.un.fill(0.0);
        wp.copy_from_slice(&ww);
        wx.fill(0.0);
        resonant.volume = resonant.node_sum(&resonant.u);
        resonant.volume_prev = resonant.volume;
        static_dv = -resonant.volume;
        resonant.prime_rings();
        resonant.un.copy_from_slice(&resonant.u);
        static_energy = resonant.kinetic_and_potential(c2r, b1r, k);
        for (t, lam) in wlam.iter().enumerate() {
            for c in 1..=wn {
                let i = t * stride + c;
                let lap = 2.0 * ww[i] - ww[i - 1] - ww[i + 1];
                static_energy += 0.5 * *lam * wcell / (k * k) * ww[i] * lap;
                let node = row_of(t) * n + col_of(c - 1);
                static_energy += law_w.potential(resonant.u[node] - ww[i] + gap[i]);
            }
        }
        resonant.un.fill(0.0);
    }

    // 스틱: 윗막의 타격점 원판
    let bn = batter.n;
    let tip = TIP_CONTACT_RADIUS_M / batter.h;
    let cy = batter.half as f64 * (1.0 + p.strike_rho);
    let mut disc: Vec<(usize, f64)> = Vec::new();
    for j in 0..bn {
        for i in 0..bn {
            let (dx, dy) = (i as f64 - batter.half as f64, j as f64 - cy);
            if dx.abs() > tip + 1.0 || dy.abs() > tip + 1.0 {
                continue;
            }
            let mut hit = 0;
            for a in 0..16 {
                for b in 0..16 {
                    let x = dx + (f64::from(a) + 0.5) / 16.0 - 0.5;
                    let y = dy + (f64::from(b) + 0.5) / 16.0 - 0.5;
                    if x * x + y * y <= tip * tip {
                        hit += 1;
                    }
                }
            }
            if hit > 0 {
                let (s, e) = batter.spans[j];
                if i < s || i >= e {
                    return Err("스틱 원판이 막 밖입니다".into());
                }
                disc.push((j * bn + i, f64::from(hit)));
            }
        }
    }
    if disc.is_empty() {
        return Err("스틱 원판이 격자와 만나지 않습니다".into());
    }
    let mut total = 0.0;
    for (_, v) in &disc {
        total += v;
    }
    let mut disc_sq = 0.0;
    for (_, v) in &mut disc {
        *v /= total;
        disc_sq += *v * *v;
    }
    let under = |z: &[f64]| {
        let mut s = 0.0;
        for (q, v) in &disc {
            s += v * z[*q];
        }
        s
    };
    let area = PI * p.radius_m * p.radius_m;
    let mass = p.stick_mass_kg;
    let gs = k * k / mass;
    let (mut xp, mut x) = (-k * p.speed_m_s, 0.0);
    // 굽힘 모드: 팁 변위 = x + Σq_i. q_i'' + 2ζω q_i' + ω²q_i = -F/m_i (힘은 스틱을 막 밖으로 민다)
    let mode_count = if p.stick_bending { 4 } else { 0 };
    let gq = k * k / STICK_MODE_MASS_KG;
    let (mut qp, mut q) = ([0.0; 4], [0.0; 4]);
    let mut qn = [0.0; 4];
    let mut mode_a = [0.0; 4]; // 1/(1+ζωk)
    let mut mode_lam = [0.0; 4]; // (ωk)²
    for i in 0..mode_count {
        (mode_a[i], mode_lam[i]) = mode_coefficients(STICK_MODES_HZ[i], k, p.damping);
    }
    let mode_z = |i: usize| 1.0 / mode_a[i] - 1.0;
    // 팁이 다음 스텝에 받는 유연도: 강체 + 모드의 합
    let mut tip_gain = gs;
    for a in mode_a.iter().take(mode_count) {
        tip_gain += gq * a;
    }
    // 뮤트젤: 3차원 공기(막의 안정 여유 2%)가 있어야 하고 타격 원판과 겹치지 않아야 한다.
    let mut gel_share = 0.0;
    let mut gel = match &p.gel {
        None => None,
        Some(g) => {
            if p.air_volume.is_none() || p.tension_modulation != 0.0 {
                return Err("뮤트젤은 3차원 공기에서만, 장력 변조 없이 쓸 수 있습니다".into());
            }
            let (patch, share) = GelPatch::new(g, &batter, p.damping, k)?;
            if patch.nodes.iter().any(|q| disc.iter().any(|(d, _)| d == q)) {
                return Err("뮤트젤이 타격점과 겹칩니다".into());
            }
            gel_share = share;
            Some(patch)
        }
    };
    let uniform = p.air && !p.air_volume.is_some_and(|a| a.inside);
    let air = if uniform { air_stiffness(p) } else { 0.0 };
    let (mut volume_air, mic_cells) = setup_air(p, &batter, &resonant, k, gel_share, mics)?;
    let scale = 0.5 * mass * p.speed_m_s * p.speed_m_s;

    let mut out = Output {
        pressure: vec![0.0; steps],
        batter_pressure: vec![0.0; steps],
        resonant_pressure: vec![0.0; steps],
        probes: vec![vec![0.0; steps]; probes.len()],
        mics: vec![Vec::with_capacity(steps); mics.len()],
        batter_nodes: batter.nodes(),
        resonant_nodes: resonant.nodes(),
        contact_points: wn * strands,
        ..Default::default()
    };
    let mut drift = 0.0f64;
    let mut increase = 0.0f64;
    let mut previous = scale + static_energy;

    for step in 0..steps {
        batter.predict();
        resonant.predict();
        // 공기: 현재 부피 변화로 압력을 정한다(도약 격자의 2차 퍼텐셜).
        let dv = batter.volume - resonant.volume - static_dv;
        let pressure = air * dv;
        if air != 0.0 {
            batter.push_uniform(-pressure * batter.h * batter.h);
            resonant.push_uniform(pressure * resonant.h * resonant.h);
        }
        if let Some(a) = &volume_air {
            let (bg, rg) = (batter.gain, resonant.gain);
            a.push((&mut batter.un, bg), (&mut resonant.un, rg));
        }
        if let Some(g) = &mut gel {
            g.step(&mut batter, k);
        }
        for (t, lam) in wlam.iter().enumerate() {
            let r = t * stride;
            if has_extra {
                let row = r..r + stride;
                wire_steps[t].advance(&ww[row.clone()], &wp[row.clone()], &mut wx[row]);
                continue;
            }
            for i in r + 1..=r + wn {
                let lw = ww[i - 1] + ww[i + 1] - 2.0 * ww[i];
                wx[i] = (2.0 * ww[i] - (1.0 - wb) * wp[i] + lam * lw) / (1.0 + wb);
            }
        }
        // 끝 부착: 막 노드에 장력의 끝 힘 T(u₁ − u₀)/h와 줄의 반 칸 질량을 더한다(질량은 음적).
        for (t, (left, right)) in ends.iter().enumerate() {
            let r = t * stride;
            let m = 0.5 * wcell / (k * k);
            let stiff = wlam[t] * wcell / (k * k);
            for (node, end, inner) in [(*left, r, r + 1), (*right, r + wn + 1, r + wn)] {
                let g = resonant.gain;
                let u = resonant.u[node];
                let free = resonant.un[node]
                    + g * (stiff * (ww[inner] - ww[end])
                        + m * (2.0 * u - (1.0 - wb) * resonant.up[node]));
                resonant.un[node] = free / (1.0 + g * m * (1.0 + wb));
                wx[end] = resonant.un[node];
            }
        }
        // 스틱(윗막)
        let x_free = 2.0 * x - xp;
        let mut tip_free = x_free;
        let mut tip_old = xp;
        for i in 0..mode_count {
            // 감쇠 도약: (1+z)q⁺ = (2-λ)q - (1-z)q⁻ - F·k²/m
            qn[i] = mode_a[i] * ((2.0 - mode_lam[i]) * q[i] - (1.0 - mode_z(i)) * qp[i]);
            tip_free += qn[i];
            tip_old += qp[i];
        }
        let eta = tip_old - under(&batter.up);
        let mut s_free = tip_free - under(&batter.un) - eta;
        let mut compliance = batter.gain * disc_sq + tip_gain;
        // 장력 변조: S = s0 + s1·fs, un += βS·lu. 팁의 Σv·lu = -w 로 접촉식에 들어간다.
        let berger = if p.tension_modulation != 0.0 {
            let (q2, pn, pp) = batter.berger_sums();
            let w_tip: f64 = {
                let mut t = 0.0;
                for (q, v) in &disc {
                    let nn = batter.n;
                    t -= v
                        * (batter.u[*q - 1]
                            + batter.u[*q + 1]
                            + batter.u[*q - nn]
                            + batter.u[*q + nn]
                            - 4.0 * batter.u[*q]);
                }
                t
            };
            let beta = batter.a * k * k / (p.batter.area_density_kg_m2 * batter.h * batter.h);
            let c = p.tension_modulation / (2.0 * area);
            let den = 1.0 + c * beta * q2;
            let s0 = c * (pn + pp) / den;
            let s1 = c * batter.gain * w_tip / den;
            // 접촉력 1 N이 S를 바꾸는 만큼 팁 변위가 달라진다: 팁의 w = -Σv·lu
            s_free += beta * w_tip * s0;
            compliance -= beta * w_tip * s1;
            Some((beta, s0, s1))
        } else {
            None
        };
        let fs = match forced {
            Some(f) => f.get(step).copied().unwrap_or(0.0),
            None => law_s.solve(eta, s_free, compliance),
        };
        for (q, v) in &disc {
            batter.un[*q] += batter.gain * v * fs;
        }
        if let Some((beta, s0, s1)) = berger {
            let added = s0 + s1 * fs;
            let ratio = 1.0 + added / p.batter.tension_n_per_m;
            out.peak_tension_ratio = out.peak_tension_ratio.max(ratio);
            if ratio > p.tension_headroom || added < -0.05 * p.batter.tension_n_per_m {
                out.tension_overrun += 1;
            }
            batter.berger_apply(beta * added);
        }
        let xn = x_free - gs * fs;
        for i in 0..mode_count {
            qn[i] -= mode_a[i] * gq * fs;
        }
        out.strike_force.push(fs);
        // 와이어(아랫막): 노드마다 독립인 스칼라 식
        let mut wire_total = 0.0;
        for t in 0..strands {
            let r = t * stride;
            let row = row_of(t) * n;
            let mut strand_total = 0.0;
            for c in 1..=wn {
                let i = r + c;
                let node = row + col_of(c - 1);
                let e = resonant.up[node] - wp[i] + gap[i];
                let s = resonant.un[node] - wx[i] + gap[i] - e;
                let g = resonant.gain + gw;
                let f = if chi == 0.0 {
                    law_w.solve(e, s, g)
                } else {
                    // f = max(0, F(s) + c·s), c = χK[e₀]^1.5/2k (현재 관통 e₀). s = s_free - g·f 를 F만 남겨 푼다.
                    // 빨리 떨어질 때 F + c·s < 0이면 접촉력은 당기지 않고 0이다(s = s_free). f ↦ f - F - c·s가
                    // 증가 함수라 자른 해도 하나뿐이고, 손실 일 (f - F)·s ≥ 0도 그대로다.
                    let c = chi * law_w.force(resonant.u[node] - ww[i] + gap[i]) / (2.0 * k);
                    let d = 1.0 / (1.0 + g * c);
                    let cons = law_w.solve(e, s * d, g * d);
                    (cons + c * (s * d - g * d * cons)).max(0.0)
                };
                strand_total += f;
                if f != 0.0 {
                    resonant.un[node] -= resonant.gain * f;
                    wx[i] += gw * f;
                    wire_total += f;
                    out.wire_contacts += 1;
                    out.peak_wire_force = out.peak_wire_force.max(f);
                }
            }
            if p.record_wires {
                out.strand_force.push(strand_total);
            }
        }

        if let Some(a) = &mut volume_air {
            a.advance((&batter.u, &batter.un), (&resonant.u, &resonant.un));
            for (m, o) in mic_cells.iter().zip(&mut out.mics) {
                o.push(a.pressure_at(m));
            }
        }
        out.wire_force.push(wire_total);
        if p.record_wires {
            let mut e = 0.0;
            for (t, lam) in wlam.iter().enumerate() {
                let row = t * stride..(t + 1) * stride;
                e += wire_energy(&ww[row.clone()], &wx[row], wcell, *lam, bend, 0.0, k);
            }
            out.wire_energy.push(e);
        }
        if p.record_energy {
            let mut e = batter.kinetic_and_potential(c2b, b1b, k)
                + resonant.kinetic_and_potential(c2r, b1r, k);
            // 공기 퍼텐셜 ½K·ΔV_{n+1}·ΔV_n (도약 격자)
            if p.tension_modulation != 0.0 {
                let pair = batter.berger_pair();
                e += p.tension_modulation / (4.0 * area) * pair * pair;
            }
            let dv_new = batter.node_sum(&batter.un) - resonant.node_sum(&resonant.un) - static_dv;
            e += 0.5 * air * dv * dv_new;
            for (t, lam) in wlam.iter().enumerate() {
                if has_extra {
                    let row = t * stride..(t + 1) * stride;
                    e += wire_energy(&ww[row.clone()], &wx[row], wcell, *lam, bend, hf, k);
                }
                for c in 1..=wn {
                    let i = t * stride + c;
                    if !has_extra {
                        let v = (wx[i] - ww[i]) / k;
                        let lap = 2.0 * wx[i] - wx[i - 1] - wx[i + 1];
                        e += wcell * 0.5 * v * v + 0.5 * *lam * wcell / (k * k) * ww[i] * lap;
                    }
                    let node = row_of(t) * n + col_of(c - 1);
                    e += 0.5
                        * (law_w.potential(resonant.un[node] - wx[i] + gap[i])
                            + law_w.potential(resonant.u[node] - ww[i] + gap[i]));
                }
            }
            if let Some(g) = &gel {
                e += g.energy(&batter, k);
            }
            for (t, _) in ends.iter().enumerate() {
                let r = t * stride;
                let stiff = wlam[t] * wcell / (k * k);
                for (end, inner) in [(r, r + 1), (r + wn + 1, r + wn)] {
                    let v = (wx[end] - ww[end]) / k;
                    e += 0.25 * wcell * v * v;
                    // 끝 칸의 장력 에너지 중 내부 항의 합에 들어가지 않은 부분
                    e += 0.5 * stiff * ww[end] * (wx[end] - wx[inner]);
                }
            }
            if let Some(a) = &volume_air {
                e += a.energy();
            }
            let v = (xn - x) / k;
            let (mut tip_new, mut tip_now) = (xn, x);
            e += 0.5 * mass * v * v;
            for i in 0..mode_count {
                let vq = (qn[i] - q[i]) / k;
                e += 0.5 * STICK_MODE_MASS_KG * (vq * vq + mode_lam[i] / (k * k) * qn[i] * q[i]);
                tip_new += qn[i];
                tip_now += q[i];
            }
            e += 0.5
                * (law_s.potential(tip_new - under(&batter.un))
                    + law_s.potential(tip_now - under(&batter.u)));
            if !e.is_finite() {
                out.diverged = true;
            }
            drift = drift.max(((e - scale - static_energy) / scale).abs());
            increase = increase.max((e - previous) / scale);
            previous = e;
        }

        if let Some(g) = &mut gel {
            g.swap();
        }
        batter.advance();
        resonant.advance();
        std::mem::swap(&mut wp, &mut ww);
        std::mem::swap(&mut ww, &mut wx);
        xp = x;
        x = xn;
        qp = q;
        q = qn;

        batter.radiate(step, k, &mut out.batter_pressure);
        resonant.radiate(step, k, &mut out.resonant_pressure);
        for ((b, r), o) in probe_taps.iter().zip(&mut out.probes) {
            batter.radiate_probe(b, step, k, o);
            resonant.radiate_probe(r, step, k, o);
        }
        out.batter_volume.push(batter.volume);
        out.resonant_volume.push(resonant.volume);
        if !batter.volume.is_finite() || batter.volume.abs() > 1e3 {
            out.diverged = true;
        }
        if out.diverged {
            break;
        }
    }
    for i in 0..steps {
        out.pressure[i] = out.batter_pressure[i] + out.resonant_pressure[i];
    }
    out.energy_drift = drift;
    out.max_step_increase = increase;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{cos, jn, sin};

    const K: f64 = 1.0 / 48_000.0;

    /// 젤의 한 노드는 막 노드(질량 M)와 이어진 두 질량 진동자다: 상대 변위 d'' + Cμd' + Kμd = 0, μ = 1/m + 1/M.
    #[test]
    fn gel_node_is_a_two_mass_oscillator() {
        let k = 1.0 / 96_000.0;
        let head = Head {
            tension_n_per_m: 3000.0,
            area_density_kg_m2: 0.353,
        };
        for (hz, zeta, damping) in [(400.0, 0.0, false), (400.0, 0.05, true), (800.0, 0.1, true)] {
            let mut m = Membrane::new(&head, 0.1778, k, false, 1.0).unwrap();
            let gel = Gel {
                center_m: [0.0, 0.0],
                mass_kg: 4.0e-3,
                area_m2: 1.2e-3,
                resonance_hz: hz,
                damping_ratio: zeta,
            };
            let (mut g, _) = GelPatch::new(&gel, &m, damping, k).unwrap();
            let q = g.nodes[0];
            let mu = 1.0 / g.m + 1.0 / m.cell;
            let w = sqrt(g.kappa * mu);
            let gamma = 0.5 * g.c * mu;
            // 처음 d = 1(조각만 위로), 정지
            g.w[0][0] = 1.0e-6;
            g.w[1][0] = 1.0e-6;
            let (mut hit, mut amps) = (Vec::new(), Vec::new());
            let mut last = 1.0e-6;
            for step in 0..4000 {
                // 장력 없이 자유로운 막 노드
                m.un[q] = 2.0 * m.u[q] - m.up[q];
                g.step(&mut m, k);
                let d = g.w[2][0] - m.un[q];
                if last > 0.0 && d <= 0.0 {
                    hit.push(step as f64 + last / (last - d));
                }
                if step % 400 == 0 {
                    amps.push((step as f64 * k, d));
                }
                last = d;
                g.swap();
                m.up[q] = m.u[q];
                m.u[q] = m.un[q];
                m.un[q] = 0.0;
                for i in 1..g.nodes.len() {
                    let r = g.nodes[i];
                    m.un[r] = 0.0;
                    m.u[r] = 0.0;
                    m.up[r] = 0.0;
                    g.w[0][i] = 0.0;
                    g.w[1][i] = 0.0;
                }
            }
            let period = (hit[hit.len() - 1] - hit[0]) / (hit.len() - 1) as f64 * k;
            let got = 2.0 * PI / period;
            let want = sqrt(w * w - gamma * gamma);
            assert!((got / want - 1.0).abs() < 0.01, "{hz} {zeta}: {got} {want}");
            // 진폭의 감쇠율: d의 에너지형 |d|² + (d'/w)² 대신 같은 위상의 극값으로 잰다
            let peak = |from: usize| -> f64 {
                let mut p2 = 0.0f64;
                for (_, d) in &amps[from..] {
                    p2 = p2.max(d.abs());
                }
                p2
            };
            if zeta > 0.0 {
                assert!(peak(5) < peak(0), "{hz} {zeta}");
            } else {
                assert!((peak(5) / peak(0) - 1.0).abs() < 0.05, "{hz} {zeta}");
            }
        }
    }

    /// 조각이 덮는 막의 넓이가 준 면적과 5% 안이고, 노드 질량의 합이 준 질량이다.
    #[test]
    fn gel_covers_the_requested_area() {
        let head = Head {
            tension_n_per_m: 3000.0,
            area_density_kg_m2: 0.353,
        };
        let m = Membrane::new(&head, 0.1778, 1.0 / 96_000.0, true, 1.0).unwrap();
        let gel = Gel {
            center_m: [-0.1031, -0.1031],
            mass_kg: 4.0e-3,
            area_m2: 1.2e-3,
            resonance_hz: 400.0,
            damping_ratio: 0.3,
        };
        let (g, _) = GelPatch::new(&gel, &m, true, 1.0 / 96_000.0).unwrap();
        let area = g.nodes.len() as f64 * m.h * m.h;
        assert!((area / gel.area_m2 - 1.0).abs() < 0.05, "{area}");
        assert!((g.m * g.nodes.len() as f64 / gel.mass_kg - 1.0).abs() < 1e-12);
    }

    /// 젤의 감쇠율: 상대 변위의 로그 감쇠가 Cμ/2다(한 주기의 반대편 극값끼리 비교).
    #[test]
    fn gel_damping_rate_matches_theory() {
        let k = 1.0 / 192_000.0;
        let head = Head {
            tension_n_per_m: 3000.0,
            area_density_kg_m2: 0.353,
        };
        let mut m = Membrane::new(&head, 0.1778, k, false, 1.0).unwrap();
        let gel = Gel {
            center_m: [0.0, 0.0],
            mass_kg: 4.0e-3,
            area_m2: 1.2e-3,
            resonance_hz: 400.0,
            damping_ratio: 0.05,
        };
        let (mut g, _) = GelPatch::new(&gel, &m, true, k).unwrap();
        let q = g.nodes[0];
        let mu = 1.0 / g.m + 1.0 / m.cell;
        let gamma = 0.5 * g.c * mu;
        g.w[0][0] = 1.0e-6;
        g.w[1][0] = 1.0e-6;
        let mut extremes: Vec<f64> = Vec::new();
        let (mut a, mut b) = (1.0e-6f64, 1.0e-6f64);
        let mut rate = Vec::new();
        for step in 0..6000 {
            m.un[q] = 2.0 * m.u[q] - m.up[q];
            g.step(&mut m, k);
            let d = g.w[2][0] - m.un[q];
            if (b - a) * (d - b) < 0.0 {
                extremes.push(b.abs());
                if extremes.len() > 1 {
                    rate.push((step as f64 * k, b.abs()));
                }
            }
            (a, b) = (b, d);
            g.swap();
            m.up[q] = m.u[q];
            m.u[q] = m.un[q];
            m.un[q] = 0.0;
        }
        let (t0, x0) = rate[2];
        let (t1, x1) = rate[rate.len() - 1];
        let got = crate::math::log10(x0 / x1) * std::f64::consts::LN_10 / (t1 - t0);
        assert!((got / gamma - 1.0).abs() < 0.01, "{got} {gamma}");
    }

    /// 파장 8h의 파동 묶음의 에너지가 exp(−2γt), γ = σ0/2 + σ1k²/2 로 준다(문헌의 손실 식).
    #[test]
    fn head_loss_matches_the_literature_decay_rate() {
        let head = Head {
            tension_n_per_m: 3000.0,
            area_density_kg_m2: 0.106,
        };
        let k = 1.0 / 96_000.0;
        for (s0, s1) in [(20.0, 5.0e-4), (200.0, 0.0), (20.0, 2.0e-3)] {
            let c2 = head.tension_n_per_m / head.area_density_kg_m2;
            let b1 = s1 / (2.0 * c2);
            let mut m = Membrane::new(&head, 0.1778, k, true, 1.0).unwrap();
            m.set_loss(0.5 * s0, b1, k);
            let kh = PI / 4.0;
            for (q, x, y) in m.positions() {
                let g = crate::math::exp(-(x * x + y * y) / (2.0 * 0.05 * 0.05));
                m.u[q] = 1.0e-4 * g * cos(kh * x / m.h);
            }
            m.up.copy_from_slice(&m.u);
            let mut energy = Vec::new();
            for step in 0..=300 {
                m.predict();
                if step == 100 || step == 300 {
                    energy.push(m.kinetic_and_potential(c2, b1, k));
                }
                m.advance();
            }
            // 이산 파수의 제곱: 축 방향 (2/h·sin(kh/2))²
            let wave = 2.0 / m.h * sin(0.5 * kh);
            let wave2 = wave * wave;
            let want = 2.0 * (0.5 * s0 + 0.5 * s1 * wave2) * 200.0 * k;
            let got = -crate::math::log10(energy[1] / energy[0]) * std::f64::consts::LN_10;
            assert!((got / want - 1.0).abs() < 0.05, "{s0} {s1}: {got} {want}");
        }
    }

    /// Stage 2 (A-1): 공기 질량을 더해도 막 재질의 손실력은 그대로다. B0 감쇠율은 σ₀/ratio가 된다.
    #[test]
    fn add_mass_keeps_the_membrane_loss_force() {
        let head = Head {
            tension_n_per_m: 4108.2,
            area_density_kg_m2: 0.106,
        };
        let (b0, b1) = (20.0, 5.0e-4 * 1.0e-6);
        let mut m = Membrane::new(&head, 0.1778, K, true, 1.0).unwrap();
        m.set_loss(b0, b1, K);
        let (cell, b0k, lam, dam) = (m.cell, m.b0k, m.lam, m.dam);
        let extra = 0.0105;
        m.add_mass(extra);
        let ratio = 1.0 + extra / 0.106;
        assert!((m.cell / cell - ratio).abs() < 1e-12);
        for (after, before) in [(m.b0k, b0k), (m.lam, lam), (m.dam, dam)] {
            assert!((m.cell * after / (cell * before) - 1.0).abs() < 1e-12);
        }
        assert!((m.a - 1.0 / (1.0 + m.b0k)).abs() < 1e-15);
        assert!((m.gain / (m.a * K * K / m.cell) - 1.0).abs() < 1e-12);
        // 장력·B1이 없는 노드(λ = dam = 0)의 속도는 스텝마다 (1 − x)/(1 + x)배, x = σ₀k/ratio.
        (m.lam, m.dam) = (0.0, 0.0);
        let (q, d) = (m.half * m.n + m.half, 1.0e-6);
        m.up[q] = 1.0 - d;
        m.u[q] = 1.0;
        m.predict();
        let got = (m.un[q] - m.u[q]) / d;
        let x = b0 * K / ratio;
        assert!((got - (1.0 - x) / (1.0 + x)).abs() < 1e-9, "{got}");
        assert!((got - crate::math::exp(-2.0 * x)).abs() < 1e-9, "{got}");
    }

    /// 손실을 바꾼 격자의 계수가 정의 γ = B0 + B1·ω²의 이산형과 같다.
    #[test]
    fn set_loss_uses_the_requested_coefficients() {
        let head = Head {
            tension_n_per_m: 3000.0,
            area_density_kg_m2: 0.106,
        };
        let mut m = Membrane::new(&head, 0.1778, K, true, 1.0).unwrap();
        m.set_loss(10.0, 1.0e-8, K);
        let c2 = 3000.0 / 0.106;
        assert!((m.b0k - 10.0 * K).abs() < 1e-18);
        assert!((m.a - 1.0 / (1.0 + 10.0 * K)).abs() < 1e-15);
        assert!((m.dam / (2.0 * 1.0e-8 * c2 * K / (m.h * m.h)) - 1.0).abs() < 1e-9);
        assert!((m.gain / (m.a * K * K / m.cell) - 1.0).abs() < 1e-12);
    }
    const OMEGA: f64 = 2.0 * PI * 1000.0;
    const FAR: f64 = 100.0;

    /// 막 전체가 `shape(x, y)·cos(ωt)`로 움직일 때 먼 관측점(θ, φ)의 음압 진폭
    fn amplitude(shape: &dyn Fn(f64, f64) -> f64, theta: f64, phi: f64) -> f64 {
        let head = Head {
            tension_n_per_m: 3000.0,
            area_density_kg_m2: 0.353,
        };
        let mut m = Membrane::new(&head, 0.1778, K, true, 1.0).unwrap();
        let at = [
            FAR * sin(theta) * cos(phi),
            FAR * sin(theta) * sin(phi),
            FAR * cos(theta),
        ];
        let taps = m.probe_taps(at, 1.0, K).unwrap();
        let steps = 14_600;
        let mut out = vec![0.0; steps + 400];
        for step in 0..steps {
            let t = step as f64 * K;
            for j in 0..m.n {
                let (s, e) = m.spans[j];
                for i in s..e {
                    let p = j * m.n + i;
                    let v = shape(
                        (i as f64 - m.half as f64) * m.h,
                        (j as f64 - m.half as f64) * m.h,
                    );
                    m.u[p] = v * cos(OMEGA * t);
                    m.up[p] = v * cos(OMEGA * (t - K));
                    m.un[p] = v * cos(OMEGA * (t - 2.0 * K));
                }
            }
            m.radiate_probe(&taps, step, K, &mut out);
        }
        out[14_100..14_580]
            .iter()
            .fold(0.0f64, |a, v| a.max(v.abs()))
    }

    /// 한 줄의 정현 모드(단순 지지)가 이산 이론값의 진동수와 감쇠율을 따른다.
    #[test]
    fn wire_modes_follow_bending_and_damping_theory() {
        let nodes = 63usize;
        for (bend, hf, wb) in [(0.1, 0.0, 0.0), (0.0, 0.05, 1e-4), (0.08, 0.03, 1e-4)] {
            let step = WireStep {
                lam: 0.02,
                bend,
                hf,
                wb,
            };
            assert!(step.stable());
            for mode in [1usize, 5, 20, 40] {
                let shape = |i: usize| sin(mode as f64 * PI * i as f64 / (nodes + 1) as f64);
                let m2 = 2.0 - 2.0 * cos(mode as f64 * PI / (nodes + 1) as f64);
                // w⁺(1+wb) = (2 - λm² - bm⁴ - hf·m²)w - (1 - wb - hf·m²)w⁻
                let a = 2.0 - 0.02 * m2 - bend * m2 * m2 - hf * m2;
                let b = 1.0 - wb - hf * m2;
                let (mut now, mut before): (Vec<f64>, Vec<f64>) = (
                    (0..nodes + 2).map(shape).collect(),
                    (0..nodes + 2).map(shape).collect(),
                );
                now[nodes + 1] = 0.0;
                before[nodes + 1] = 0.0;
                let mut x = (1.0, 1.0);
                for _ in 0..500 {
                    let mut next = vec![0.0; nodes + 2];
                    step.advance(&now, &before, &mut next);
                    before = now;
                    now = next;
                    x = ((a * x.0 - b * x.1) / (1.0 + wb), x.0);
                }
                for (i, v) in now.iter().enumerate().take(nodes + 1).skip(1) {
                    assert!((v - x.0 * shape(i)).abs() < 1e-9, "{mode} {i}");
                }
            }
        }
    }

    /// 물성(T, EI, μ, σ0, σ1)에서 직접 계산한 연속 이론: e^{-(σ0+σ1K²)t}·cos(ωt), ω² = (TK² + EI·K⁴)/μ - σ²
    #[test]
    fn wire_modes_match_the_continuous_beam() {
        use crate::math::exp;
        let (nodes, k, length) = (255usize, 1.0 / 192_000.0, 0.33);
        let (tension, mu, ei, s0, s1) = (5.0, 3e-3, 1.4e-5, 20.0, 1e-2);
        let h = length / (nodes + 1) as f64;
        let step = WireStep {
            lam: tension / mu * k * k / (h * h),
            bend: ei / mu * k * k / (h * h * h * h),
            hf: 2.0 * s1 * k / (h * h),
            wb: s0 * k,
        };
        assert!(step.stable());
        for mode in [1usize, 4, 10] {
            let wave = mode as f64 * PI / length;
            let sigma = s0 + s1 * wave * wave;
            let omega =
                sqrt((tension * wave * wave + ei * wave * wave * wave * wave) / mu - sigma * sigma);
            let shape = |i: usize, t: f64| {
                let x = wave * h * i as f64;
                exp(-sigma * t) * cos(omega * t) * if i > nodes { 0.0 } else { sin(x) }
            };
            let mut before: Vec<f64> = (0..nodes + 2).map(|i| shape(i, 0.0)).collect();
            let mut now: Vec<f64> = (0..nodes + 2).map(|i| shape(i, k)).collect();
            for n in 2..2000 {
                let mut next = vec![0.0; nodes + 2];
                step.advance(&now, &before, &mut next);
                (before, now) = (now, next);
                let t = n as f64 * k;
                let center = nodes.div_ceil(2) / mode.max(1);
                let error = (now[center] - shape(center, t)).abs();
                assert!(error < 0.02, "모드 {mode} 스텝 {n}: {error}");
            }
        }
    }

    /// 등록 기준 O2와 그 절대값: 먼 관측점의 피스톤 음압 ρω²a²/(2r)·2J1(x)/x, x = ka sinθ
    #[test]
    #[ignore = "수 초 걸리므로 --release로 실행"]
    fn probe_piston_level_and_directivity() {
        let axis = amplitude(&|_, _| 1.0, 0.0, 0.0);
        let a = 0.1778;
        let level = AIR_DENSITY * OMEGA * OMEGA * a * a / (2.0 * FAR);
        assert!((axis / level - 1.0).abs() < 0.02, "{axis} {level}");
        let x = OMEGA / SOUND_SPEED * a * 0.5;
        let expected = 2.0 * jn(1, x) / x;
        for phi in [0.0, PI / 2.0] {
            let side = amplitude(&|_, _| 1.0, PI / 6.0, phi);
            assert!((side / axis / expected - 1.0).abs() < 0.02, "{phi}");
        }
    }

    /// m = 1 모드: 먼 관측점의 크기는 2π·|∫J1(αr)J1(kr sinθ)r dr|·|cos φ|에 비례한다.
    #[test]
    #[ignore = "수 초 걸리므로 --release로 실행"]
    fn probe_dipole_mode() {
        let a = 0.1778;
        let alpha = 3.831_705_970_207_512 / a;
        let ks = OMEGA / SOUND_SPEED * 0.5;
        let n = 20_000;
        let mut integral = 0.0;
        for i in 0..n {
            let r = (i as f64 + 0.5) / n as f64 * a;
            integral += jn(1, alpha * r) * jn(1, ks * r) * r;
        }
        integral *= a / n as f64;
        let expected = AIR_DENSITY * OMEGA * OMEGA / FAR * integral.abs();
        let shape = |x: f64, y: f64| {
            let r = sqrt(x * x + y * y);
            if r == 0.0 {
                0.0
            } else {
                jn(1, alpha * r) * x / r
            }
        };
        let x_side = amplitude(&shape, PI / 6.0, 0.0);
        assert!(
            (x_side / expected - 1.0).abs() < 0.02,
            "{x_side} {expected}"
        );
        let y_side = amplitude(&shape, PI / 6.0, PI / 2.0);
        assert!(y_side < 0.01 * expected, "{y_side}");
    }

    /// 등록 기준 T1: 축대칭 1차 모드를 크게 놓았을 때 장력 변조가 만드는 주기 변화가 Duffing 해석해와 맞는다.
    #[test]
    fn berger_matches_duffing_for_a_single_mode() {
        let head = Head {
            tension_n_per_m: 3000.0,
            area_density_kg_m2: 0.353,
        };
        let (radius, area) = (0.1778, PI * 0.1778 * 0.1778);
        let eta = 4.9e5;
        let period = |amplitude: f64, eta: f64| -> f64 {
            let mut m = Membrane::new(&head, radius, K, false, 2.0).unwrap();
            for j in 0..m.n {
                let (s, e) = m.spans[j];
                for i in s..e {
                    let x = (i as f64 - m.half as f64) * m.h;
                    let y = (j as f64 - m.half as f64) * m.h;
                    let r = sqrt(x * x + y * y);
                    let v = amplitude * jn(0, 2.404_825_557_695_773 * r / radius);
                    m.u[j * m.n + i] = v;
                    m.up[j * m.n + i] = v;
                }
            }
            m.volume = m.node_sum(&m.u);
            let mut times = Vec::new();
            let mut last = m.volume;
            for step in 0..24_000 {
                m.predict();
                if eta != 0.0 {
                    let (q2, pn, pp) = m.berger_sums();
                    let beta = m.a * K * K / (head.area_density_kg_m2 * m.h * m.h);
                    let c = eta / (2.0 * area);
                    m.berger_apply(beta * c * (pn + pp) / (1.0 + c * beta * q2));
                }
                m.advance();
                if last < 0.0 && m.volume >= 0.0 {
                    times.push(step as f64 + 1.0 - m.volume / (m.volume - last));
                }
                last = m.volume;
            }
            (times[times.len() - 1] - times[0]) / (times.len() - 1) as f64
        };
        // Duffing: q'' + ω0²(1 + γq²)q = 0, γ = η/T0·α²J1(α)²/R², 주기 = 4∫dq/√(…)
        let alpha = 2.404_825_557_695_773;
        let j1 = jn(1, alpha);
        let gamma = eta / 3000.0 * alpha * alpha * j1 * j1 / (radius * radius);
        let a = 0.006;
        let n = 20_000;
        let mut integral = 0.0;
        for i in 0..n {
            let theta = (i as f64 + 0.5) / n as f64 * PI / 2.0;
            let q = a * sin(theta);
            // q = a sinθ 로 바꾸면 dq = a cosθ dθ, ½q'² = ω0²(½(a²-q²) + ¼γ(a⁴-q⁴))
            integral += 1.0 / sqrt(1.0 + 0.5 * gamma * (a * a + q * q));
        }
        let ratio = (PI / 2.0) / (integral * PI / 2.0 / n as f64);
        // ratio = T_lin / T_nl = f_nl / f_lin
        let lin = period(1e-6, 0.0);
        let nl = period(a, eta);
        assert!(
            ((lin / nl) / ratio - 1.0).abs() < 0.005,
            "{} {ratio}",
            lin / nl
        );
    }

    /// 굽힘 모드의 자유 진동수와 감쇠(도약법의 분산 0.6%까지 허용)
    #[test]
    fn stick_mode_rings_at_its_frequency() {
        for hz in STICK_MODES_HZ {
            let (a, lam) = mode_coefficients(hz, K, true);
            let z = 1.0 / a - 1.0;
            let (mut qp, mut q) = (1.0, 1.0);
            let (mut crossings, mut first, mut last) = (0u32, 0.0, 0.0);
            let mut amplitude = 0.0f64;
            for n in 0..4800 {
                let qn = a * ((2.0 - lam) * q - (1.0 - z) * qp);
                if q < 0.0 && qn >= 0.0 {
                    let t = n as f64 + 1.0 - qn / (qn - q);
                    if crossings == 0 {
                        first = t;
                    }
                    last = t;
                    crossings += 1;
                }
                if n > 4800 - 240 {
                    amplitude = amplitude.max(qn.abs());
                }
                (qp, q) = (q, qn);
            }
            let f = f64::from(crossings - 1) / ((last - first) * K);
            assert!((f / hz - 1.0).abs() < 0.006, "{hz} -> {f}");
            let expected =
                crate::math::exp(-STICK_MODE_DAMPING_RATIO * 2.0 * PI * hz * (4800.0 - 240.0) * K);
            assert!(
                (amplitude / expected - 1.0).abs() < 0.1,
                "{hz}: {amplitude} {expected}"
            );
        }
    }

    /// 등록 기준 O1: θ = 0 관측점은 축상 출력과 같다.
    #[test]
    fn probe_on_axis_matches_dry() {
        let p = Params {
            seconds: 0.01,
            ..Params::default()
        };
        let o = simulate_with(&p, &[[0.0, 0.0, DRY_DISTANCE_M]]).unwrap();
        let peak = o.pressure.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        for (a, b) in o.pressure.iter().zip(&o.probes[0]) {
            assert!((a - b).abs() <= 1e-9 * peak);
        }
    }

    /// 작업 1-3: 초고장력(--unhinged)으로 격자 칸이 반지름보다 크면 half = 0, h = ∞ 대신 Err다.
    #[test]
    fn membrane_without_a_single_cell_is_rejected() {
        let k = 1.0 / 96_000.0;
        let stiff = Head {
            tension_n_per_m: 1.0e12,
            area_density_kg_m2: 1.0e-3,
        };
        let e = Membrane::new(&stiff, 0.1778, k, true, 1.0).err().unwrap();
        assert!(e.contains("격자가 생기지 않습니다"), "{e}");
        let p = Params {
            batter: stiff,
            seconds: 0.001,
            ..Params::default()
        };
        assert!(simulate(&p).is_err());
        assert!(crate::performance::perform(&p, &Default::default()).is_err());
    }

    /// 작업 1-3: 막 노드에 아주 가까운 관측점(소리가 두 스텝 안에 닿음)은 지연 언더플로 대신 Err다.
    #[test]
    fn probe_closer_than_two_steps_is_rejected() {
        assert!(Ring::at(1.0e-3, 1.0, 1.0 / 96_000.0).is_err());
        assert!(Ring::at(0.0, 1.0, 1.0 / 96_000.0).is_err());
        assert_eq!(Ring::at(1.0, 1.0, 1.0 / 96_000.0).unwrap().delay, 278);
        let p = Params {
            seconds: 0.001,
            ..Params::default()
        };
        let e = simulate_with(&p, &[[0.0, 0.0, 1.0e-3]]).err().unwrap();
        assert!(e.contains("너무 가깝습니다"), "{e}");
        assert!(simulate_with(&p, &[[0.0, 0.0, 0.5]]).is_ok());
    }
}
