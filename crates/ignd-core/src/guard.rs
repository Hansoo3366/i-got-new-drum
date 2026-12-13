//! 아티팩트 Guard(6.4절): 스트레이너 전환 구간의 클릭·팝·DC 점프 검사.

#[derive(Debug, Clone)]
pub struct ClickVerdict {
    pub passed: bool,
    /// 전환 ±10 ms에서 샘플 간 차의 최대 ÷ 타격 첫 20 ms에서 샘플 간 차의 최대.
    /// 잴 수 없으면(NaN, 무음, 기준 구간이 빔) None이다.
    pub jump_ratio: Option<f64>,
    /// 전환 전후 20 ms 평균의 차 ÷ 신호 피크. 전환의 시작·끝 앞이나 뒤에 신호가 없으면 None이다.
    pub dc_ratio: Option<f64>,
}

/// `strike_s`에 시작한 타격의 첫 20 ms를 기준으로, `switch_s`의 전환을 검사한다.
/// 전환이 끝나는 시각은 `switch_s + ramp_s`다. NaN이 있거나, 전환의 시작·끝 앞이나 뒤에 DC를 잴 신호가 없으면
/// 실패다(잴 수 없는 비는 None).
pub fn click_guard(x: &[f64], fs: f64, strike_s: f64, switch_s: f64, ramp_s: f64) -> ClickVerdict {
    let fail = ClickVerdict {
        passed: false,
        jump_ratio: None,
        dc_ratio: None,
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
    // 구간이 신호 시작 앞이나 끝 뒤로 넘어 비면 None(0/0 = NaN을 만들지 않는다). 시작과 끝을 똑같이 다룬다.
    let mean = |a: usize, b: usize| -> Option<f64> {
        let s = x.get(a..b).filter(|s| !s.is_empty())?;
        let mut t = 0.0;
        for v in s {
            t += v;
        }
        Some(t / s.len() as f64)
    };
    // 전환 시작 10 ms 전부터 끝난 뒤 50 ms까지 전체를 검사한다(등록한 ±10 ms보다 넓다).
    let jump = jumps(at(switch_s - 0.01), at(switch_s + ramp_s + 0.05));
    let mut dc = 0.0f64;
    for t in [switch_s, switch_s + ramp_s] {
        // 전환의 시작·끝 앞이나 뒤에 신호가 없으면 DC를 잴 수 없으므로 통과로 보지 않는다.
        let (Some(before), Some(after)) = (mean(at(t - 0.02), at(t)), mean(at(t), at(t + 0.02)))
        else {
            return ClickVerdict {
                jump_ratio: Some(jump / reference),
                ..fail
            };
        };
        dc = dc.max((before - after).abs());
    }
    let (jump_ratio, dc_ratio) = (jump / reference, dc / peak);
    ClickVerdict {
        passed: jump_ratio <= 1.0 && dc_ratio < 0.01,
        jump_ratio: Some(jump_ratio),
        dc_ratio: Some(dc_ratio),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decay(fs: f64, seconds: f64) -> Vec<f64> {
        (0..(fs * seconds) as usize)
            .map(|i| {
                let t = i as f64 / fs;
                crate::math::exp(-30.0 * t) * crate::math::sin(2.0 * crate::math::PI * 200.0 * t)
            })
            .collect()
    }

    /// 전환이 신호 끝을 넘으면 DC 구간이 비어 NaN이 되던 것을 통과로 묵살하지 않는다.
    #[test]
    fn switch_past_the_end_is_not_passed_silently() {
        let fs = 48_000.0;
        let x = decay(fs, 0.4);
        let inside = click_guard(&x, fs, 0.0, 0.1, 0.15);
        assert!(inside.passed, "{inside:?}");
        assert!(inside.dc_ratio.is_some_and(f64::is_finite), "{inside:?}");
        for (switch, ramp) in [(0.3, 0.15), (0.25, 0.15), (0.4, 0.15), (0.5, 0.0)] {
            let v = click_guard(&x, fs, 0.0, switch, ramp);
            assert!(!v.passed && v.dc_ratio.is_none(), "{switch} {ramp} {v:?}");
            assert!(!v.jump_ratio.is_some_and(f64::is_nan), "{v:?}");
        }
        // 끝 바로 앞에서 끝나는 전환은 남은 샘플로 잰다.
        let near = click_guard(&x, fs, 0.0, 0.2, 0.19);
        assert!(near.dc_ratio.is_some_and(f64::is_finite), "{near:?}");
    }

    /// 시작 경계도 끝 경계와 같다: 0 s의 전환은 앞 20 ms가 비어 DC를 잴 수 없으므로 통과가 아니다.
    /// 예전에는 빈 앞 구간을 한 샘플(0..1)로 늘려 읽어 통과할 수 있었다.
    #[test]
    fn switch_at_the_very_start_is_not_passed_silently() {
        let fs = 48_000.0;
        let x = decay(fs, 0.4);
        let v = click_guard(&x, fs, 0.0, 0.0, 0.15);
        assert!(!v.passed && v.dc_ratio.is_none(), "{v:?}");
        assert!(v.jump_ratio.is_some_and(f64::is_finite), "{v:?}");
        // 시작 바로 뒤의 전환은 남은 앞 샘플로 잰다(끝 쪽의 `near`와 대칭).
        let near = click_guard(&x, fs, 0.0, 0.005, 0.15);
        assert!(near.dc_ratio.is_some_and(f64::is_finite), "{near:?}");
    }
}
