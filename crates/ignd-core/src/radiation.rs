//! Dry 원음(5.1절): 자유 음장, 배터 헤드 중심 축상 1 m 음압.
//!
//! 배플 평면 음원의 Rayleigh 적분 p(t) = ρ0/(2π) ∫ a(t - s/c)/s dS 를 축상에서 쓴다.
//! 축상에서는 각도 적분이 cos(mθ)를 정확히 0으로 만들어 m = 0 모드만 남고,
//! ρdρ = s ds 이므로 p(t) = ρ0 ∫ φ(ρ(s))·a(t - s/c) ds 로 줄어든다. (근사가 아니라 축상 항등식)
use crate::math::{cos, sqrt, PI};

pub const AIR_DENSITY: f64 = 1.2041; // 20 °C
pub const SOUND_SPEED: f64 = 343.2; // 20 °C
pub const DRY_DISTANCE_M: f64 = 1.0;

/// 스텝 평균 가속도(스텝 중점에 놓인다)에 곱할 FIR. 지연의 정수부는 `delay`로 분리한다.
#[derive(Debug, Clone)]
pub struct RadiationFir {
    pub delay: usize,
    pub taps: Vec<f64>,
}

/// 구간 [-1, 1] 가우스–르장드르 절점과 가중치
fn gauss_legendre(n: usize) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut x = cos(PI * (i as f64 + 0.75) / (n as f64 + 0.5));
        let mut dp = 1.0;
        for _ in 0..100 {
            let (mut p0, mut p1) = (1.0, x);
            for k in 2..=n {
                let kf = k as f64;
                let p2 = ((2.0 * kf - 1.0) * x * p1 - (kf - 1.0) * p0) / kf;
                p0 = p1;
                p1 = p2;
            }
            dp = n as f64 * (x * p1 - p0) / (x * x - 1.0);
            let step = p1 / dp;
            x -= step;
            if step.abs() < 1e-15 {
                break;
            }
        }
        out.push((x, 2.0 / ((1.0 - x * x) * dp * dp)));
    }
    out
}

/// 반지름 `radius` 원판의 축대칭 모양 `shape(r/R)`에 대한 축상 방사 FIR.
/// 거리 적분은 가우스–르장드르, 분수 지연은 3차 라그랑주 보간이다.
/// 첫 탭의 지연(반 스텝을 더한 지연의 올림 − 2)이 음수가 되는 거리는 인과적이지 않아 거부한다.
pub fn axial_fir(
    radius: f64,
    distance: f64,
    dt: f64,
    nodes: usize,
    shape: impl Fn(f64) -> f64,
) -> Result<RadiationFir, String> {
    let s_max = sqrt(distance * distance + radius * radius);
    let half = 0.5 * (s_max - distance);
    let mid = 0.5 * (s_max + distance);
    // 가속도가 스텝 중점 값이라 반 스텝을 더한다.
    let delay_of = |s: f64| s / SOUND_SPEED / dt + 0.5;
    let nearest = delay_of(distance).ceil();
    if !(nearest >= 2.0 && delay_of(s_max).is_finite()) {
        return Err(format!(
            "관측 거리 {distance} m가 너무 가깝습니다: 방사 FIR의 첫 탭 지연이 음수가 됩니다"
        ));
    }
    let first = nearest as usize - 2;
    let last = delay_of(s_max).ceil() as usize + 1;
    let mut taps = vec![0.0; last - first + 1];
    for (x, w) in gauss_legendre(nodes) {
        let s = mid + half * x;
        let rho = sqrt((s * s - distance * distance).max(0.0)) / radius;
        let gain = AIR_DENSITY * w * half * shape(rho);
        let d = delay_of(s);
        let base = d.ceil();
        let mu = base - d;
        let lag = [
            -mu * (mu - 1.0) * (mu - 2.0) / 6.0,
            (mu + 1.0) * (mu - 1.0) * (mu - 2.0) / 2.0,
            -(mu + 1.0) * mu * (mu - 2.0) / 2.0,
            (mu + 1.0) * mu * (mu - 1.0) / 6.0,
        ];
        // lag[k]는 지연 base + 1 - k 에 대응한다.
        for (k, l) in lag.iter().enumerate() {
            taps[base as usize + 1 - k - first] += gain * l;
        }
    }
    Ok(RadiationFir { delay: first, taps })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 작업 1-3: 지연 d = s/(c·dt) + 1/2의 올림이 2보다 작으면(s ≤ c·dt/2) 첫 탭 지연 base − 2가 음수라
    /// 거부한다(언더플로 대신 Err). 바로 바깥은 첫 탭 지연 0으로 받는다.
    #[test]
    fn axial_fir_rejects_a_distance_closer_than_two_steps() {
        let dt = 1.0 / 48_000.0;
        for distance in [0.0, 0.25 * SOUND_SPEED * dt, 0.5 * SOUND_SPEED * dt] {
            assert!(
                axial_fir(0.1, distance, dt, 16, |_| 1.0).is_err(),
                "{distance}"
            );
        }
        let near = axial_fir(0.1, 0.6 * SOUND_SPEED * dt, dt, 16, |_| 1.0).unwrap();
        assert_eq!(near.delay, 0);
        assert!(axial_fir(0.1, 1.0, dt, 16, |_| 1.0).is_ok());
    }
}
