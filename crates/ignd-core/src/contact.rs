//! 스틱–막 접촉. 스틱은 집중 질량, 접촉력은 Hertz형 F = K·δ^1.5.
//!
//! 힘을 한 스텝 동안 일정한 값으로 두고 F = ΔV/Δδ(이산 기울기)로 정한다.
//! 일정한 힘이 한 일은 막 쪽 F·Δu, 스틱 쪽 -F·Δx로 정확하므로, 접촉 에너지 변화
//! F·Δδ까지 합치면 감쇠 손실을 뺀 총에너지가 수치적으로도 보존된다.
use crate::math::{jn, sqrt};
use crate::membrane::{Mode, Stepper};

/// 추정 물성(보정 전). 5A 스틱 약 50 g 중 타격점에서 느껴지는 유효 질량.
pub const STICK_EFFECTIVE_MASS_KG: f64 = 0.017;
/// 추정 물성(보정 전). 나무 팁과 PET 헤드의 Hertz 강성 [N/m^1.5].
pub const CONTACT_STIFFNESS: f64 = 1.0e8;

/// 추정 물성(보정 전). 팁과 헤드가 맞닿는 원판의 반지름 [m].
/// 점 접촉(반지름 0)은 유연도가 로그로 발산해 음색이 모드 차단 주파수에 좌우된다.
pub const TIP_CONTACT_RADIUS_M: f64 = 0.003;

/// 팁 원판에서 평균한 모드 모양. 고유함수는 헬름홀츠 방정식의 해라서 원판 평균이
/// 중심값 × 2J1(ka)/(ka)로 정확히 떨어진다(원판이 막 안에 있을 때).
pub fn tip_shape(mode: &Mode, radius_m: f64, strike_rho: f64) -> f64 {
    let ka = mode.zero * TIP_CONTACT_RADIUS_M / radius_m;
    mode.shape(strike_rho, 0.0) * 2.0 * jn(1, ka) / ka
}

fn potential(delta: f64) -> f64 {
    if delta <= 0.0 {
        0.0
    } else {
        CONTACT_STIFFNESS * 0.4 * delta * delta * sqrt(delta)
    }
}

fn mean_force(delta: f64, s: f64) -> f64 {
    // Δδ가 매우 작으면 나눗셈 대신 중점의 힘을 쓴다(뺄셈 소거 방지).
    if s.abs() <= 1e-9 * delta.abs() || s == 0.0 {
        let mid = delta + 0.5 * s;
        if mid <= 0.0 {
            0.0
        } else {
            CONTACT_STIFFNESS * mid * sqrt(mid)
        }
    } else {
        (potential(delta + s) - potential(delta)) / s
    }
}

/// s = s_free - compliance·F(s)를 푼다. F는 s에 대해 비감소라 해가 하나뿐이다.
fn solve(delta: f64, s_free: f64, compliance: f64) -> f64 {
    let f_hi = mean_force(delta, s_free);
    if f_hi <= 0.0 {
        return 0.0;
    }
    let (mut lo, mut hi) = (s_free - compliance * f_hi, s_free);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        if mid - s_free + compliance * mean_force(delta, mid) > 0.0 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    // s를 다시 F로 바꿀 때도 같은 식을 써야 에너지 관계가 유지된다.
    (s_free - 0.5 * (lo + hi)) / compliance
}

#[derive(Debug, Clone)]
pub struct ContactResult {
    /// 각 스텝 동안 일정한 접촉력 [N]
    pub force: Vec<f64>,
    pub peak_force_n: f64,
    /// 힘이 0이 아닌 구간의 총 길이
    pub contact_duration_s: f64,
    pub contact_count: usize,
    pub stick_exit_speed_m_s: f64,
    /// 초기 에너지 대비, 한 스텝에서 관측된 총에너지 증가의 최댓값
    pub max_energy_increase_rel: f64,
    pub final_energy_rel: f64,
}

/// `window_s` 동안 모든 모드와 스틱을 함께 적분한다. 감쇠를 0으로 덮어쓰려면
/// `damping_scale`에 0을 준다(에너지 보존 검증용).
pub fn simulate(
    modes: &[Mode],
    radius_m: f64,
    strike_rho: f64,
    speed_m_s: f64,
    dt: f64,
    window_s: f64,
    damping_scale: f64,
) -> Result<ContactResult, String> {
    let shapes: Vec<f64> = modes
        .iter()
        .map(|m| tip_shape(m, radius_m, strike_rho))
        .collect();
    let steppers = modes
        .iter()
        .map(|m| Stepper::new(m.omega, m.gamma * damping_scale, dt))
        .collect::<Result<Vec<_>, _>>()?;

    // 단위 힘이 한 스텝 뒤 타격점 변위에 주는 양
    let mut membrane_compliance = 0.0;
    for k in 0..modes.len() {
        membrane_compliance += shapes[k] * shapes[k] / modes[k].mass * steppers[k].b1;
    }
    let mass = STICK_EFFECTIVE_MASS_KG;
    let compliance = membrane_compliance + 0.5 * dt * dt / mass;

    let steps = (window_s / dt).ceil() as usize;
    let mut q = vec![0.0; modes.len()];
    let mut v = vec![0.0; modes.len()];
    let (mut x, mut vx, mut u) = (0.0, speed_m_s, 0.0);
    let energy_0 = 0.5 * mass * speed_m_s * speed_m_s;
    let mut energy_prev = energy_0;
    let mut force = Vec::with_capacity(steps);
    let mut result = ContactResult {
        force: Vec::new(),
        peak_force_n: 0.0,
        contact_duration_s: 0.0,
        contact_count: 0,
        stick_exit_speed_m_s: 0.0,
        max_energy_increase_rel: 0.0,
        final_energy_rel: 1.0,
    };
    let mut touching = false;

    for _ in 0..steps {
        // 힘이 없을 때의 변위 변화로 시작해 접촉력을 푼다.
        let mut u_free = 0.0;
        for k in 0..modes.len() {
            u_free += shapes[k] * steppers[k].step(q[k], v[k], 0.0).0;
        }
        let delta = x - u;
        let s_free = dt * vx - (u_free - u);
        let f = solve(delta, s_free, compliance);

        let mut energy = 0.0;
        u = 0.0;
        for k in 0..modes.len() {
            let (nq, nv) = steppers[k].step(q[k], v[k], f * shapes[k] / modes[k].mass);
            q[k] = nq;
            v[k] = nv;
            u += shapes[k] * nq;
            let w = modes[k].omega;
            energy += 0.5 * modes[k].mass * (nv * nv + w * w * nq * nq);
        }
        x += dt * vx - 0.5 * dt * dt * f / mass;
        vx -= dt * f / mass;
        energy += 0.5 * mass * vx * vx + potential(x - u);

        result.max_energy_increase_rel = result
            .max_energy_increase_rel
            .max((energy - energy_prev) / energy_0);
        energy_prev = energy;
        result.peak_force_n = result.peak_force_n.max(f);
        if f > 0.0 {
            result.contact_duration_s += dt;
            if !touching {
                result.contact_count += 1;
            }
        }
        touching = f > 0.0;
        force.push(f);
    }
    if touching {
        return Err("접촉 계산 구간이 끝날 때까지 스틱이 떨어지지 않았습니다".into());
    }
    result.force = force;
    result.stick_exit_speed_m_s = -vx;
    result.final_energy_rel = energy_prev / energy_0;
    Ok(result)
}
