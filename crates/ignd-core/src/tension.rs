//! 8러그 비균일 장력장(G3, SN-03, 기획서 4.2). 러그의 경계 장력에서 막 안의 등방 장력 T(x, y)를 푼다.
//!
//! 평면 응력 탄성에서 체적력이 없으면 평균 응력 (σxx + σyy)/2는 조화함수다(Airy 응력함수가 이중조화). 그래서
//! 막 안의 T를 경계값을 가진 라플라스 해로 두고, 편차 응력(이방성)은 버린다(기획서의 "보정된 장력장 근사").
//! 경계값은 러그 값을 각도에 따라 주기적으로 선형 보간한 것이라 러그 값 사이에 있고, 이산 최대원리로
//! 막 안의 T도 [min, max] 안이다.
use crate::math::{atan2, sin, PI};

/// 러그 수
pub const LUGS: usize = 8;
/// SOR의 최대 반복 수와 수렴 기준(갱신량 ≤ 기준 × 최대 러그 장력)
const MAX_SWEEPS: usize = 100_000;
const SWEEP_TOL: f64 = 1e-12;

/// 러그 값이 모두 양수이고 유한한지
pub fn check_lugs(lugs: &[f64; LUGS]) -> Result<(), String> {
    if lugs.iter().all(|t| t.is_finite() && *t > 0.0) {
        Ok(())
    } else {
        Err(format!("러그 장력은 양수이고 유한해야 합니다: {lugs:?}"))
    }
}

/// 8러그의 평균(합의 순서 고정)
pub fn lug_mean(lugs: &[f64; LUGS]) -> f64 {
    let mut s = 0.0;
    for t in lugs {
        s += t;
    }
    s / LUGS as f64
}

/// 각도 θ의 경계 장력: 러그 m(각도 2πm/8)의 값을 주기적으로 선형 보간한다.
pub fn boundary_tension(lugs: &[f64; LUGS], theta: f64) -> f64 {
    let step = 2.0 * PI / LUGS as f64;
    let mut s = theta / step;
    s -= (s / LUGS as f64).floor() * LUGS as f64;
    let m = s.floor();
    let f = s - m;
    let m = (m as usize).min(LUGS - 1);
    (1.0 - f) * lugs[m] + f * lugs[(m + 1) % LUGS]
}

/// 막 격자(n × n, 중심 half, 행마다 막 안 구간 spans)의 노드 장력. 막 안 노드와 그 바깥 이웃(경계 노드)에
/// 값이 있고 나머지는 평균이다. 러그가 모두 같으면 상수가 정확한 해이므로 풀지 않는다.
pub(crate) fn solve_field(
    lugs: &[f64; LUGS],
    n: usize,
    half: usize,
    spans: &[(usize, usize)],
) -> Result<Vec<f64>, String> {
    check_lugs(lugs)?;
    if lugs.iter().all(|t| *t == lugs[0]) {
        return Ok(vec![lugs[0]; n * n]);
    }
    let mean = lug_mean(lugs);
    let top = lugs.iter().copied().fold(f64::MIN, f64::max);
    let mut t = vec![mean; n * n];
    let inside = |i: usize, j: usize| {
        let (s, e) = spans[j];
        i >= s && i < e
    };
    // 경계 노드: 막 안 노드의 4이웃 중 막 밖인 것. 값은 그 노드 각도의 경계 장력.
    for (j, (s, e)) in spans.iter().enumerate() {
        for i in *s..*e {
            for (a, b) in [(i - 1, j), (i + 1, j), (i, j - 1), (i, j + 1)] {
                if !inside(a, b) {
                    let (x, y) = (a as f64 - half as f64, b as f64 - half as f64);
                    t[b * n + a] = boundary_tension(lugs, atan2(y, x));
                }
            }
        }
    }
    let omega = 2.0 / (1.0 + sin(PI / (2.0 * half.max(1) as f64)));
    for _ in 0..MAX_SWEEPS {
        let mut change = 0.0f64;
        for (j, (s, e)) in spans.iter().enumerate() {
            for p in j * n + s..j * n + e {
                let d = 0.25 * (t[p - 1] + t[p + 1] + t[p - n] + t[p + n]) - t[p];
                t[p] += omega * d;
                change = change.max(d.abs());
            }
        }
        if change <= SWEEP_TOL * top {
            return Ok(t);
        }
    }
    Err("러그 장력장의 라플라스 풀이가 수렴하지 않았습니다".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundary_interpolates_between_lugs() {
        let lugs = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let step = 2.0 * PI / 8.0;
        for m in 0..8 {
            assert!((boundary_tension(&lugs, m as f64 * step) - lugs[m]).abs() < 1e-12);
        }
        assert!((boundary_tension(&lugs, 0.5 * step) - 1.5).abs() < 1e-12);
        // 주기: 러그 7과 러그 0 사이, 음의 각도
        assert!((boundary_tension(&lugs, 7.5 * step) - 4.5).abs() < 1e-12);
        assert!((boundary_tension(&lugs, -0.5 * step) - 4.5).abs() < 1e-12);
        assert!(check_lugs(&[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, -1.0]).is_err());
        assert!(check_lugs(&[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, f64::NAN]).is_err());
    }
}
