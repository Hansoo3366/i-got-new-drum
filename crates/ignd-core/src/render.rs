//! 명세 → Dry 음압 신호.
use crate::contact::{self, ContactResult};
use crate::math::{cos, sin, PI};
use crate::membrane::{self, Mode, Stepper};
use crate::radiation::{self, axial_fir};
use crate::spec::{Spec, SAMPLE_RATE_HZ};
use serde::Serialize;

/// 0 dBFS에 대응하는 음압. 파일마다 정규화하지 않아야 강도 차이가 보존된다.
pub const FULL_SCALE_PA: f64 = 200.0;

#[derive(Debug, Clone, Serialize)]
pub struct SolverConfig {
    /// 내부 적분 주파수 = 48 kHz × oversample
    pub oversample: usize,
    pub mode_cutoff_hz: f64,
    pub contact_window_s: f64,
    /// 방사 거리 적분의 가우스 절점 수
    pub radiation_nodes: usize,
    /// 예산 가드. 넘으면 차단 주파수를 몰래 낮추지 않고 오류로 중단한다(12절).
    pub max_modes: usize,
}

impl Default for SolverConfig {
    fn default() -> Self {
        SolverConfig {
            oversample: 4,
            mode_cutoff_hz: 20_000.0,
            contact_window_s: 0.030,
            radiation_nodes: 128,
            max_modes: 50_000,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Stats {
    pub f01_analytic_hz: f64,
    /// 접촉 계산에 쓴 전체 모드 수(타격 방향 cos 모드)
    pub modes_in_contact: usize,
    /// Dry 음압에 기여하는 축대칭 모드 수
    pub modes_radiating: usize,
    pub contact_peak_force_n: f64,
    pub contact_duration_s: f64,
    pub contact_count: usize,
    pub stick_exit_speed_m_s: f64,
    pub max_energy_increase_rel: f64,
    pub peak_pressure_pa: f64,
}

#[derive(Debug, Clone)]
pub struct Rendered {
    /// 48 kHz 음압 [Pa]
    pub pressure_pa: Vec<f64>,
    pub stats: Stats,
}

/// 이 엔진이 쓴 근사의 목록. manifest에 그대로 기록한다. 수치는 상수에서 직접 찍는다.
pub fn approximations(cfg: &SolverConfig) -> Vec<String> {
    vec![
        "방사: 헤드를 무한 배플에 놓인 평면 음원으로 보고 Rayleigh 적분. 쉘 회절과 뒷면 단락을 무시해 저역 지향성이 부정확함".into(),
        "방사: 축상에서는 비축대칭(m>0) 모드의 음압이 정확히 0이라 Dry에는 (0,n) 모드만 있음(근사가 아니라 이 청취점의 성질)".into(),
        format!(
            "공기: 밀도 {} kg/m^3, 음속 {} m/s(20 °C) 고정, 공기 흡음 없음",
            radiation::AIR_DENSITY, radiation::SOUND_SPEED
        ),
        "공기: 부가 질량과 방사 손실을 막 운동에 되먹이지 않음(실제 헤드보다 f01이 높게 나옴)".into(),
        "막: 굽힘 강성 0, 완전 고정 경계, 작은 변위(장력 변조 없음), 균일 장력".into(),
        format!(
            "막: 모드를 {} Hz에서 절단(그 위의 접촉 유연도는 빠짐)",
            cfg.mode_cutoff_hz
        ),
        format!(
            "감쇠: gamma = {} + {:e}*omega^2 [1/s], 보정 전 추정값",
            membrane::DAMPING_B0, membrane::DAMPING_B1
        ),
        format!(
            "접촉: 집중 질량 스틱 {} kg, 반지름 {} m 원판에 고른 압력, F = {:e}*delta^1.5, 보정 전 추정값. 접촉 손실·팁 곡률에 따른 면적 변화·중력·스틱 휨 없음",
            contact::STICK_EFFECTIVE_MASS_KG, contact::TIP_CONTACT_RADIUS_M, contact::CONTACT_STIFFNESS
        ),
        format!(
            "접촉: 타격 {} s 뒤의 재접촉은 계산하지 않음. 그 시점에 붙어 있으면 오류로 중단",
            cfg.contact_window_s
        ),
        format!(
            "적분: 내부 {} Hz, 스텝마다 힘이 일정하다고 보고 모드를 정확 적분, 접촉력은 이산 기울기",
            f64::from(SAMPLE_RATE_HZ) * cfg.oversample as f64
        ),
        format!(
            "방사 수치: 가우스–르장드르 {}절점, 분수 지연은 3차 라그랑주 보간",
            cfg.radiation_nodes
        ),
        format!(
            "출력: 선형 위상 FIR로 48 kHz로 내림(어택 앞에 미세한 pre-ringing), 0 dBFS = {FULL_SCALE_PA} Pa 고정, 디더 없음"
        ),
    ]
}

fn internal_dt(cfg: &SolverConfig) -> f64 {
    1.0 / (f64::from(SAMPLE_RATE_HZ) * cfg.oversample as f64)
}

fn prepare(spec: &Spec, cfg: &SolverConfig) -> Result<(Vec<Mode>, ContactResult), String> {
    spec.validate()?;
    let estimate = membrane::estimated_mode_count(&spec.instrument, cfg.mode_cutoff_hz);
    if estimate > cfg.max_modes {
        return Err(format!(
            "예산 초과: {} Hz까지 모드 약 {estimate}개가 필요하지만 한도는 {}개입니다",
            cfg.mode_cutoff_hz, cfg.max_modes
        ));
    }
    let modes = membrane::modes(&spec.instrument, cfg.mode_cutoff_hz);
    let strike = spec.strike_radius_normalized();
    let contact = contact::simulate(
        &modes,
        spec.instrument.radius_m,
        strike,
        spec.strike.speed_m_s,
        internal_dt(cfg),
        cfg.contact_window_s,
        1.0,
    )?;
    Ok((modes, contact))
}

pub fn render(spec: &Spec, cfg: &SolverConfig) -> Result<Rendered, String> {
    let (modes, contact) = prepare(spec, cfg)?;
    let dt = internal_dt(cfg);
    let out_len = (spec.render.duration_s * f64::from(SAMPLE_RATE_HZ)).round() as usize;
    let total = out_len * cfg.oversample;
    let strike = spec.strike_radius_normalized();

    let mut pressure = vec![0.0; total];
    let mut radiating = 0;
    // 고정 순서: modes의 (m, n) 순서대로 더한다(5.3절).
    for mode in modes.iter().filter(|m| m.m == 0) {
        radiating += 1;
        let fir = axial_fir(
            spec.instrument.radius_m,
            radiation::DRY_DISTANCE_M,
            dt,
            cfg.radiation_nodes,
            |rho| mode.shape(rho, 0.0),
        )?;
        // 선형 시불변이므로 긴 응답 대신 짧은 접촉력에 방사 FIR을 먼저 걸어도 같다.
        let gain = contact::tip_shape(mode, spec.instrument.radius_m, strike) / mode.mass;
        let mut drive = vec![0.0; contact.force.len() + fir.taps.len()];
        for (i, f) in contact.force.iter().enumerate() {
            for (k, t) in fir.taps.iter().enumerate() {
                drive[i + k] += f * t * gain;
            }
        }
        let stepper = Stepper::new(mode.omega, mode.gamma, dt)?;
        let (mut q, mut v) = (0.0, 0.0);
        for (i, p) in pressure.iter_mut().enumerate().skip(fir.delay) {
            let f = drive.get(i - fir.delay).copied().unwrap_or(0.0);
            let (nq, nv) = stepper.step(q, v, f);
            *p += (nv - v) / dt;
            q = nq;
            v = nv;
        }
    }

    let pressure_pa = decimate(&pressure, cfg.oversample, out_len);
    let mut peak = 0.0f64;
    for p in &pressure_pa {
        if !p.is_finite() {
            return Err("출력에 NaN 또는 Inf가 있습니다".into());
        }
        peak = peak.max(p.abs());
    }
    Ok(Rendered {
        pressure_pa,
        stats: Stats {
            f01_analytic_hz: membrane::analytic_f01_hz(&spec.instrument),
            modes_in_contact: modes.len(),
            modes_radiating: radiating,
            contact_peak_force_n: contact.peak_force_n,
            contact_duration_s: contact.contact_duration_s,
            contact_count: contact.contact_count,
            stick_exit_speed_m_s: contact.stick_exit_speed_m_s,
            max_energy_increase_rel: contact.max_energy_increase_rel,
            peak_pressure_pa: peak,
        },
    })
}

/// 막 위 한 점의 속도(48 kHz). Dry에 나타나지 않는 m>0 모드까지 검증하는 진단용이다.
pub fn render_surface_velocity(
    spec: &Spec,
    cfg: &SolverConfig,
    rho: f64,
    theta: f64,
) -> Result<Vec<f64>, String> {
    let (modes, contact) = prepare(spec, cfg)?;
    let dt = internal_dt(cfg);
    let out_len = (spec.render.duration_s * f64::from(SAMPLE_RATE_HZ)).round() as usize;
    let strike = spec.strike_radius_normalized();
    let mut velocity = vec![0.0; out_len * cfg.oversample];
    for mode in &modes {
        let stepper = Stepper::new(mode.omega, mode.gamma, dt)?;
        let gain = contact::tip_shape(mode, spec.instrument.radius_m, strike) / mode.mass;
        let shape = mode.shape(rho, theta);
        let (mut q, mut v) = (0.0, 0.0);
        for (i, out) in velocity.iter_mut().enumerate() {
            let f = contact.force.get(i).copied().unwrap_or(0.0) * gain;
            (q, v) = stepper.step(q, v, f);
            *out += shape * v;
        }
    }
    Ok(decimate(&velocity, cfg.oversample, out_len))
}

/// Blackman 창 sinc 저역 통과 뒤 솎아내기. 위상 지연은 보정된다.
fn decimate(x: &[f64], factor: usize, out_len: usize) -> Vec<f64> {
    if factor == 1 {
        return x[..out_len].to_vec();
    }
    let half = 32 * factor;
    // 저역 통과 차단을 출력 나이퀴스트의 92%(22.08 kHz)에 둔다.
    let fc = 0.46 / factor as f64;
    let mut h = Vec::with_capacity(2 * half + 1);
    for k in 0..=2 * half {
        let t = k as f64 - half as f64;
        let a = 2.0 * PI * k as f64 / (2 * half) as f64;
        let window = 0.42 - 0.5 * cos(a) + 0.08 * cos(2.0 * a);
        let sinc = if t == 0.0 {
            2.0 * fc
        } else {
            sin(2.0 * PI * fc * t) / (PI * t)
        };
        h.push(window * sinc);
    }
    let mut sum = 0.0;
    for v in &h {
        sum += v;
    }
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let center = i * factor;
        let mut acc = 0.0;
        for (k, c) in h.iter().enumerate() {
            if let Some(idx) = (center + k).checked_sub(half) {
                if let Some(v) = x.get(idx) {
                    acc += c * v;
                }
            }
        }
        out.push(acc / sum);
    }
    out
}
