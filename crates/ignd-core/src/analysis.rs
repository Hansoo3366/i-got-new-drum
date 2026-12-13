//! 음향 지표: 어택 상승 시간, 스펙트럴 센트로이드, 모드 피크, 에너지.
use crate::math::{cos, log10, sin, PI};
use serde::{Deserialize, Serialize};

/// 접촉이 끝난 뒤의 자유 진동만 보려고 온셋에서 건너뛰는 시간
const MODE_SKIP_S: f64 = 0.030;
const WINDOW_RISE_S: f64 = 0.010;
const PEAK_FLOOR_DB: f64 = -60.0;
/// f01 후보로 인정하는 최소 레벨(최대 피크 대비)
const F01_FLOOR_DB: f64 = -40.0;
const PEAK_MIN_SPACING_HZ: f64 = 15.0;
const MAX_PEAKS: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModePeak {
    pub hz: f64,
    /// 최대 피크 대비 레벨
    pub level_db: f64,
    pub ratio_to_f01: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnosis {
    pub sample_rate_hz: u32,
    pub duration_s: f64,
    /// 입력 단위의 절대 피크(WAV는 풀스케일 1.0)
    pub peak: f64,
    /// Σx²/fs
    pub energy: f64,
    /// |x|가 처음 피크의 10%에 닿는 시각
    pub onset_s: f64,
    /// |x|가 피크의 10%에서 90%에 처음 닿기까지의 시간
    pub attack_rise_ms: f64,
    /// 20 Hz–20 kHz 파워 가중 평균 주파수
    pub spectral_centroid_hz: f64,
    /// 최대 피크에서 -40 dB 이내인 가장 낮은 모드 피크
    pub f01_hz: f64,
    pub mode_peaks: Vec<ModePeak>,
}

pub fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    assert!(n.is_power_of_two() && im.len() == n);
    if n < 2 {
        return;
    }
    let shift = usize::BITS - n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> shift;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let twiddle: Vec<(f64, f64)> = (0..n / 2)
        .map(|k| {
            let a = -2.0 * PI * k as f64 / n as f64;
            (cos(a), sin(a))
        })
        .collect();
    let mut len = 2;
    while len <= n {
        let stride = n / len;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = twiddle[k * stride];
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len *= 2;
    }
}

fn power_spectrum(x: &[f64], min_len: usize) -> Vec<f64> {
    let n = x.len().max(min_len).next_power_of_two();
    let mut re = x.to_vec();
    re.resize(n, 0.0);
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..=n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}

fn centroid(x: &[f64], fs: f64) -> f64 {
    let p = power_spectrum(x, 0);
    let bin = fs / (2 * (p.len() - 1)) as f64;
    let (mut num, mut den) = (0.0, 0.0);
    for (k, v) in p.iter().enumerate() {
        let f = k as f64 * bin;
        if (20.0..=20_000.0).contains(&f) {
            num += f * v;
            den += v;
        }
    }
    if den > 0.0 {
        num / den
    } else {
        0.0
    }
}

/// 자유 진동 구간의 스펙트럼 피크. 10 ms Hann 상승 뒤 끝까지 Hann 하강하는 비대칭 창을 쓴다.
/// 상승을 짧게 해 빨리 죽는 모드를 살리되, 급하게 자르면 낮은 모드의 누설이 가짜 피크를
/// 만들므로 0으로 두지는 않는다. 4배 이상 0채움 뒤 로그 파워의 포물선 보간으로 주파수를 잰다.
fn mode_peaks(x: &[f64], fs: f64) -> Vec<ModePeak> {
    let n = x.len();
    let rise = (WINDOW_RISE_S * fs) as usize;
    if n < 4 * rise {
        return Vec::new();
    }
    let windowed: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let phase = if i < rise {
                i as f64 / rise as f64 - 1.0
            } else {
                (i - rise) as f64 / (n - rise) as f64
            };
            v * 0.5 * (1.0 + cos(PI * phase))
        })
        .collect();
    let p = power_spectrum(&windowed, 4 * n);
    let bin = fs / (2 * (p.len() - 1)) as f64;
    let db: Vec<f64> = p.iter().map(|v| 10.0 * log10(v.max(1e-300))).collect();
    let lo = (20.0 / bin).ceil() as usize;
    let hi = ((20_000.0 / bin) as usize).min(p.len().saturating_sub(2));
    // 샘플레이트가 아주 낮으면 20 Hz–20 kHz 구간이 스펙트럼에 없다.
    if lo > hi {
        return Vec::new();
    }
    let spread = (PEAK_MIN_SPACING_HZ / bin).ceil() as usize;
    let mut top = f64::NEG_INFINITY;
    for v in &db[lo..=hi] {
        top = top.max(*v);
    }
    let mut peaks = Vec::new();
    for k in lo.max(1)..=hi {
        if db[k] < top + PEAK_FLOOR_DB || db[k] <= db[k - 1] || db[k] < db[k + 1] {
            continue;
        }
        let a = k.saturating_sub(spread);
        let b = (k + spread).min(db.len() - 1);
        if db[a..=b].iter().any(|v| *v > db[k]) {
            continue;
        }
        let (l, c, r) = (db[k - 1], db[k], db[k + 1]);
        let curve = l - 2.0 * c + r;
        let off = if curve < 0.0 {
            0.5 * (l - r) / curve
        } else {
            0.0
        };
        peaks.push(ModePeak {
            hz: (k as f64 + off) * bin,
            level_db: c - top,
            ratio_to_f01: 0.0,
        });
    }
    peaks
}

/// `fs`는 정수 Hz. 무음이면 주파수 지표는 0이 된다.
pub fn diagnose(x: &[f64], sample_rate_hz: u32) -> Result<Diagnosis, String> {
    if let Some(i) = x.iter().position(|v| !v.is_finite()) {
        return Err(format!("{i}번째 표본이 NaN 또는 Inf입니다"));
    }
    let fs = f64::from(sample_rate_hz);
    let mut peak = 0.0f64;
    let mut sum = 0.0;
    for v in x {
        peak = peak.max(v.abs());
        sum += v * v;
    }
    if peak == 0.0 {
        return Err("무음이라 진단할 수 없습니다".into());
    }
    let first_at = |level: f64| x.iter().position(|v| v.abs() >= level * peak).unwrap_or(0);
    let (t10, t90) = (first_at(0.1), first_at(0.9));
    let start = t10 + (MODE_SKIP_S * fs) as usize;
    let mut peaks = if start < x.len() {
        mode_peaks(&x[start..], fs)
    } else {
        Vec::new()
    };
    let f01 = peaks
        .iter()
        .find(|p| p.level_db >= F01_FLOOR_DB)
        .map_or(0.0, |p| p.hz);
    peaks.truncate(MAX_PEAKS);
    if f01 > 0.0 {
        for p in &mut peaks {
            p.ratio_to_f01 = p.hz / f01;
        }
    }
    Ok(Diagnosis {
        sample_rate_hz,
        duration_s: x.len() as f64 / fs,
        peak,
        energy: sum / fs,
        onset_s: t10 as f64 / fs,
        attack_rise_ms: (t90 - t10) as f64 / fs * 1000.0,
        spectral_centroid_hz: centroid(x, fs),
        f01_hz: f01,
        mode_peaks: peaks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 작업 1-3: 샘플레이트가 40 Hz보다 낮으면 20 Hz–20 kHz 구간이 스펙트럼에 없다(lo > hi). 패닉 없이 피크가 비어야 한다.
    #[test]
    fn very_low_sample_rate_does_not_panic() {
        let x: Vec<f64> = (0..2000)
            .map(|i| sin(0.3 * i as f64) * crate::math::exp(-(i as f64) / 500.0))
            .collect();
        for fs in [1, 10, 30, 39] {
            let d = diagnose(&x, fs).unwrap();
            assert!(d.mode_peaks.is_empty(), "{fs}");
        }
        assert!(diagnose(&x, 48_000).is_ok());
        assert!(mode_peaks(&[1.0], 30.0).is_empty());
    }
}
