//! 2:1 내림(96 kHz → 48 kHz). 위상 0 FIR(Kaiser 창)로 24 kHz 위를 눌러 접촉에서 생긴 고역의 에일리어싱을 막는다.
use crate::math::{sin, sqrt, PI};

const HALF: usize = 80;
/// 통과 20 kHz, 차단 28 kHz(48 kHz로 내린 뒤 20 kHz 이하로 되접히지 않는다) 사이의 중심
const CUTOFF_HZ: f64 = 24_000.0;

/// 0차 변형 베셀 함수 (급수)
fn i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    let q = x * x / 4.0;
    for k in 1..60 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < 1e-18 * sum {
            break;
        }
    }
    sum
}

/// 96 kHz 신호를 48 kHz로 내린다. 출력 길이는 입력의 절반(올림)이다.
pub fn decimate_by_two(x: &[f64]) -> Vec<f64> {
    let beta = 9.0;
    let fc = CUTOFF_HZ / 96_000.0;
    let mut h: Vec<f64> = (0..=HALF)
        .map(|k| {
            let w = i0(beta * sqrt(1.0 - (k as f64 / HALF as f64) * (k as f64 / HALF as f64)))
                / i0(beta);
            let s = if k == 0 {
                2.0 * fc
            } else {
                let a = PI * k as f64;
                sin(2.0 * fc * a) / a
            };
            s * w
        })
        .collect();
    // 직류 이득을 정확히 1로 맞춘다.
    let mut dc = h[0];
    for v in &h[1..] {
        dc += 2.0 * v;
    }
    for v in &mut h {
        *v /= dc;
    }
    (0..x.len().div_ceil(2))
        .map(|i| {
            let c = 2 * i;
            let mut y = x[c] * h[0];
            for (k, g) in h.iter().enumerate().skip(1) {
                let left = if c >= k { x[c - k] } else { 0.0 };
                let right = x.get(c + k).copied().unwrap_or(0.0);
                y += g * (left + right);
            }
            y
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain(hz: f64) -> f64 {
        let x: Vec<f64> = (0..9600)
            .map(|i| sin(2.0 * PI * hz * i as f64 / 96_000.0))
            .collect();
        let y = decimate_by_two(&x);
        y[1000..3800].iter().fold(0.0f64, |m, v| m.max(v.abs()))
    }

    #[test]
    fn passband_is_flat_and_aliases_are_removed() {
        for hz in [100.0, 1000.0, 5000.0, 12_000.0, 18_000.0] {
            assert!((gain(hz) - 1.0).abs() < 0.01, "{hz}: {}", gain(hz));
        }
        // 30 kHz 이상은 -80 dB 아래로 눌려야 18 kHz 이하로 되접히지 않는다.
        for hz in [30_000.0, 36_000.0, 45_000.0] {
            assert!(gain(hz) < 1e-4, "{hz}: {}", gain(hz));
        }
    }
}
