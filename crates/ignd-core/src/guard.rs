//! 아티팩트 Guard(6.4절): 스트레이너 전환 구간의 클릭·팝·DC 점프 검사.

#[derive(Debug, Clone)]
pub struct ClickVerdict {
    pub passed: bool,
    /// 전환 ±10 ms에서 샘플 간 차의 최대 ÷ 타격 첫 20 ms에서 샘플 간 차의 최대
    pub jump_ratio: f64,
    /// 전환 전후 20 ms 평균의 차 ÷ 신호 피크
    pub dc_ratio: f64,
}

/// `strike_s`에 시작한 타격의 첫 20 ms를 기준으로, `switch_s`의 전환을 검사한다.
/// 전환이 끝나는 시각은 `switch_s + ramp_s`다. NaN이 있으면 실패다.
pub fn click_guard(x: &[f64], fs: f64, strike_s: f64, switch_s: f64, ramp_s: f64) -> ClickVerdict {
    let fail = ClickVerdict {
        passed: false,
        jump_ratio: f64::INFINITY,
        dc_ratio: f64::INFINITY,
    };
    if x.iter().any(|v| !v.is_finite()) {
        return fail;
    }
    let at = |t: f64| ((t * fs).round().max(0.0) as usize).min(x.len());
    let jumps = |a: usize, b: usize| -> f64 {
        x.get(a..b)
            .unwrap_or(&[])
            .windows(2)
            .fold(0.0, |m, w| f64::max(m, (w[1] - w[0]).abs()))
    };
    let peak = x.iter().fold(0.0, |m, v| f64::max(m, v.abs()));
    let reference = jumps(at(strike_s), at(strike_s + 0.02));
    if peak == 0.0 || reference == 0.0 {
        return fail;
    }
    let mean = |a: usize, b: usize| -> f64 {
        let s = &x[a..b.max(a + 1).min(x.len())];
        let mut t = 0.0;
        for v in s {
            t += v;
        }
        t / s.len() as f64
    };
    // 전환 시작 10 ms 전부터 끝난 뒤 50 ms까지 전체를 검사한다(등록한 ±10 ms보다 넓다).
    let jump = jumps(at(switch_s - 0.01), at(switch_s + ramp_s + 0.05));
    let mut dc = 0.0f64;
    for t in [switch_s, switch_s + ramp_s] {
        dc = dc.max((mean(at(t - 0.02), at(t)) - mean(at(t), at(t + 0.02))).abs());
    }
    let (jump_ratio, dc_ratio) = (jump / reference, dc / peak);
    ClickVerdict {
        passed: jump_ratio <= 1.0 && dc_ratio < 0.01,
        jump_ratio,
        dc_ratio,
    }
}
