//! 음향 지표: 어택 상승 시간, 스펙트럴 센트로이드, 모드 피크, 에너지.
//! G2 지표(PRD 6.2절, `experiments/tools/drum_metrics.py`·`strength.py`와 같은 정의): 크레스트 팩터,
//! 몸통/중역 비, 2–10 kHz 비율, 대역 감쇠, Q1 피크 비, 2–10 kHz 엔벨로프 거칠기. 이 지표들은 |x|가
//! 처음 피크의 2%에 닿는 표본(`onset_index`)부터 재고, 구간이 모자라면 None이다(JSON에서는 null).
use crate::math::{cos, log10, sin, sqrt, PI};
use serde::{Deserialize, Serialize};

/// 접촉이 끝난 뒤의 자유 진동만 보려고 온셋에서 건너뛰는 시간
const MODE_SKIP_S: f64 = 0.030;
const WINDOW_RISE_S: f64 = 0.010;
const PEAK_FLOOR_DB: f64 = -60.0;
/// f01 후보로 인정하는 최소 레벨(최대 피크 대비)
const F01_FLOOR_DB: f64 = -40.0;
const PEAK_MIN_SPACING_HZ: f64 = 15.0;
const MAX_PEAKS: usize = 16;
/// G2 지표의 온셋: 피크 대비 비율(drum_metrics.py의 `onset`)
pub const ONSET_FRACTION: f64 = 0.02;
/// 스펙트럼 비율을 재는 FFT 길이의 하한(drum_metrics.py의 `1 << 17`)
const RATIO_FFT_LEN: usize = 1 << 17;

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
    /// 0–100 ms(2% 온셋부터)의 피크 ÷ RMS
    #[serde(default)]
    pub crest_factor: Option<f64>,
    /// 0–100 ms 스펙트럼의 125–250 Hz ÷ 500–1000 Hz 에너지 [dB]
    #[serde(default)]
    pub body_mid_db: Option<f64>,
    /// 0–100 ms 스펙트럼의 2–10 kHz ÷ 60 Hz–16 kHz 에너지 [dB]
    #[serde(default)]
    pub band_2k_10k_db: Option<f64>,
    /// 100–500 Hz 대역 신호의 평균 제곱, 0–20 ms ÷ 80–100 ms [dB]
    #[serde(default)]
    pub lf_drop_db: Option<f64>,
    /// 2–10 kHz 대역 신호의 평균 제곱, 0–20 ms ÷ 80–100 ms [dB]
    #[serde(default)]
    pub hf_drop_db: Option<f64>,
    /// 0–60 ms 최대 |x| ÷ 0–3 ms 최대 |x|
    #[serde(default)]
    pub q1_peak_ratio: Option<f64>,
    /// 2–10 kHz 엔벨로프의 거칠기(0–100 ms): 빠른 엔벨로프(0.2 ms 이동 평균)와 느린 엔벨로프(5 ms)의
    /// 차의 RMS ÷ 느린 엔벨로프의 평균. 두 창 모두 가운데 정렬. 일정한 소리는 0, 100% AM은 약 0.71.
    #[serde(default)]
    pub envelope_roughness: Option<f64>,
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

/// |x|가 처음 `ONSET_FRACTION` × 피크에 닿는 표본. 무음이면 0.
pub fn onset_index(x: &[f64]) -> usize {
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if peak == 0.0 {
        return 0;
    }
    x.iter()
        .position(|v| v.abs() > ONSET_FRACTION * peak)
        .unwrap_or(0)
}

/// [lo, hi) 바깥 성분을 FFT에서 지운 신호(벽돌 대역 통과, 길이 2배 이상으로 0채움)
pub fn bandpass(x: &[f64], fs: f64, lo: f64, hi: f64) -> Vec<f64> {
    if x.is_empty() {
        return Vec::new();
    }
    let n = (2 * x.len()).next_power_of_two();
    let mut re = x.to_vec();
    re.resize(n, 0.0);
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    for k in 0..n {
        // 음의 주파수 칸은 대칭 자리의 주파수로 판단
        let f = k.min(n - k) as f64 * fs / n as f64;
        if f < lo || f >= hi {
            re[k] = 0.0;
            im[k] = 0.0;
        }
    }
    // 역변환 = conj(FFT(conj X)) / n
    for v in &mut im {
        *v = -*v;
    }
    fft(&mut re, &mut im);
    re.truncate(x.len());
    for v in &mut re {
        *v /= n as f64;
    }
    re
}

/// 대역 [lo, hi)의 에너지 Σy²/fs (y = `bandpass`)
pub fn band_energy(x: &[f64], fs: f64, lo: f64, hi: f64) -> f64 {
    let mut e = 0.0;
    for v in bandpass(x, fs, lo, hi) {
        e += v * v;
    }
    e / fs
}

/// 스펙트럼 칸의 합(대역마다). 비율만 쓰므로 정규화하지 않는다.
fn band_sums(x: &[f64], fs: f64, bands: &[(f64, f64)]) -> Vec<f64> {
    let p = power_spectrum(x, RATIO_FFT_LEN);
    let bin = fs / (2 * (p.len() - 1)) as f64;
    let mut sums = vec![0.0; bands.len()];
    for (k, v) in p.iter().enumerate() {
        let f = k as f64 * bin;
        for (s, (lo, hi)) in sums.iter_mut().zip(bands) {
            if f >= *lo && f < *hi {
                *s += v;
            }
        }
    }
    sums
}

fn ratio_db(num: f64, den: f64) -> Option<f64> {
    (num > 0.0 && den > 0.0).then(|| 10.0 * log10(num / den))
}

/// 가운데 정렬 이동 평균(창 `w` 표본, 양 끝은 창이 들어가는 곳만)
fn centered_mean(x: &[f64], w: usize) -> Vec<f64> {
    let mut prefix = vec![0.0; x.len() + 1];
    for (i, v) in x.iter().enumerate() {
        prefix[i + 1] = prefix[i] + v;
    }
    (0..=x.len() - w)
        .map(|i| (prefix[i + w] - prefix[i]) / w as f64)
        .collect()
}

/// G2 지표. `x`는 2% 온셋부터 자른 신호.
struct G2 {
    crest_factor: Option<f64>,
    body_mid_db: Option<f64>,
    band_2k_10k_db: Option<f64>,
    lf_drop_db: Option<f64>,
    hf_drop_db: Option<f64>,
    q1_peak_ratio: Option<f64>,
    envelope_roughness: Option<f64>,
}

fn g2_metrics(x: &[f64], fs: f64) -> G2 {
    let k = |ms: f64| (ms * fs / 1000.0) as usize;
    let max_abs = |v: &[f64]| v.iter().fold(0.0f64, |m, y| m.max(y.abs()));
    let full = x.len() >= k(100.0) && k(100.0) > 0;
    let head = &x[..k(100.0).min(x.len())];
    let crest_factor = full.then(|| {
        let mut sum = 0.0;
        for v in head {
            sum += v * v;
        }
        max_abs(head) / sqrt(sum / head.len() as f64)
    });
    let (body_mid_db, band_2k_10k_db) = if full {
        let s = band_sums(
            head,
            fs,
            &[
                (125.0, 250.0),
                (500.0, 1000.0),
                (2000.0, 10_000.0),
                (60.0, 16_000.0),
            ],
        );
        (ratio_db(s[0], s[1]), ratio_db(s[2], s[3]))
    } else {
        (None, None)
    };
    let drop = |lo: f64, hi: f64| {
        if !full {
            return None;
        }
        let y = bandpass(&x[..k(400.0).min(x.len())], fs, lo, hi);
        let mean_sq = |a: f64, b: f64| {
            let w = &y[k(a)..k(b)];
            let mut e = 0.0;
            for v in w {
                e += v * v;
            }
            e / w.len().max(1) as f64
        };
        ratio_db(mean_sq(0.0, 20.0), mean_sq(80.0, 100.0))
    };
    let q1_peak_ratio = (x.len() >= k(60.0) && k(3.0) > 0).then(|| {
        let early = max_abs(&x[..k(3.0)]);
        (early > 0.0).then(|| max_abs(&x[..k(60.0)]) / early)
    });
    let (fast, slow) = (
        ((0.2e-3 * fs).round() as usize).max(1),
        ((5.0e-3 * fs).round() as usize).max(1),
    );
    let envelope_roughness = (full && head.len() >= slow).then(|| {
        let env: Vec<f64> = bandpass(head, fs, 2000.0, 10_000.0)
            .iter()
            .map(|v| v.abs())
            .collect();
        let (f, s) = (centered_mean(&env, fast), centered_mean(&env, slow));
        // 두 이동 평균의 가운데를 맞춘다: f[i + off] ↔ s[i]
        let off = (slow - fast) / 2;
        let (mut num, mut den) = (0.0, 0.0);
        for (i, sv) in s.iter().enumerate() {
            let d = f[i + off] - sv;
            num += d * d;
            den += sv;
        }
        let m = s.len() as f64;
        (den > 0.0).then(|| sqrt(num / m) / (den / m))
    });
    G2 {
        crest_factor,
        body_mid_db,
        band_2k_10k_db,
        lf_drop_db: drop(100.0, 500.0),
        hf_drop_db: drop(2000.0, 10_000.0),
        q1_peak_ratio: q1_peak_ratio.flatten(),
        envelope_roughness: envelope_roughness.flatten(),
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
    let g2 = g2_metrics(&x[onset_index(x)..], fs);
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
        crest_factor: g2.crest_factor,
        body_mid_db: g2.body_mid_db,
        band_2k_10k_db: g2.band_2k_10k_db,
        lf_drop_db: g2.lf_drop_db,
        hf_drop_db: g2.hf_drop_db,
        q1_peak_ratio: g2.q1_peak_ratio,
        envelope_roughness: g2.envelope_roughness,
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

    fn tone(fs: f64, n: usize, f: impl Fn(f64) -> f64) -> Vec<f64> {
        (0..n).map(|i| f(i as f64 / fs)).collect()
    }
    const TAU: f64 = 2.0 * PI;

    /// Stage 4A: 정현파의 크레스트 팩터는 √2, 두 음의 대역 비는 진폭비로 정해진다.
    #[test]
    fn g2_ratios_of_steady_tones() {
        let fs = 48_000.0;
        let d = diagnose(&tone(fs, 9600, |t| sin(TAU * 480.0 * t)), 48_000).unwrap();
        assert!(
            (d.crest_factor.unwrap() - sqrt(2.0)).abs() < 2e-3,
            "{:?}",
            d.crest_factor
        );
        // 몸통/중역: 200 Hz 진폭 1, 700 Hz 진폭 0.25 → 20·log10(4) = 12.04 dB
        let x = tone(fs, 9600, |t| {
            sin(TAU * 200.0 * t) + 0.25 * sin(TAU * 700.0 * t)
        });
        let d = diagnose(&x, 48_000).unwrap();
        assert!(
            (d.body_mid_db.unwrap() - 20.0 * log10(4.0)).abs() < 0.05,
            "{:?}",
            d.body_mid_db
        );
        // 2–10 kHz 비: 1 kHz 진폭 1, 5 kHz 진폭 0.5 → 10·log10(0.25 / 1.25) = −6.99 dB
        let x = tone(fs, 9600, |t| {
            sin(TAU * 1000.0 * t) + 0.5 * sin(TAU * 5000.0 * t)
        });
        let d = diagnose(&x, 48_000).unwrap();
        assert!(
            (d.band_2k_10k_db.unwrap() - 10.0 * log10(0.2)).abs() < 0.05,
            "{:?}",
            d.band_2k_10k_db
        );
    }

    /// 지수 감쇠 e^{−t/τ}의 대역 감쇠는 10·log10(e)·2·0.08/τ (같은 길이 창 둘이 80 ms 떨어짐)
    #[test]
    fn g2_band_drops_of_exponential_decay() {
        let fs = 48_000.0;
        let x = tone(fs, 24_000, |t| {
            crate::math::exp(-t / 0.05) * sin(TAU * 300.0 * t)
                + crate::math::exp(-t / 0.02) * 0.5 * sin(TAU * 5000.0 * t)
        });
        let d = diagnose(&x, 48_000).unwrap();
        let want = |tau: f64| 10.0 * log10(core::f64::consts::E) * 0.16 / tau;
        assert!(
            (d.lf_drop_db.unwrap() - want(0.05)).abs() < 0.2,
            "{:?} {}",
            d.lf_drop_db,
            want(0.05)
        );
        assert!(
            (d.hf_drop_db.unwrap() - want(0.02)).abs() < 0.2,
            "{:?} {}",
            d.hf_drop_db,
            want(0.02)
        );
    }

    #[test]
    fn g2_q1_peak_ratio() {
        // 0–3 ms 피크 0.5, 30 ms에 피크 1.0 → 2
        let mut x = vec![0.0; 9600];
        x[10] = 0.5;
        x[1440] = -1.0;
        let d = diagnose(&x, 48_000).unwrap();
        assert_eq!(d.q1_peak_ratio, Some(2.0));
    }

    /// 2–10 kHz 반송파(4.8 kHz, 0.2 ms 창에 정확히 한 주기)를 200 Hz(5 ms 창에 한 주기)로 깊이 m만큼
    /// 진폭 변조하면 거칠기 ≈ m/√2 (빠른 창의 감쇠 sinc(0.04) ≈ 0.997). 변조가 없으면 0에 가깝다.
    #[test]
    fn g2_envelope_roughness_of_am_tone() {
        let fs = 48_000.0;
        for m in [0.0, 0.25, 0.5] {
            let x = tone(fs, 9600, |t| {
                (1.0 + m * sin(TAU * 200.0 * t)) * sin(TAU * 4800.0 * t)
            });
            let r = diagnose(&x, 48_000).unwrap().envelope_roughness.unwrap();
            let want = m / sqrt(2.0) * 0.997;
            assert!((r - want).abs() < 0.01, "m {m}: {r} vs {want}");
        }
    }

    /// 100 ms보다 짧으면 잴 수 없는 지표는 None(JSON null)이고 NaN/Inf가 새지 않는다.
    #[test]
    fn g2_short_signal_reports_none_not_nan() {
        let x = tone(48_000.0, 2400, |t| sin(TAU * 300.0 * t));
        let d = diagnose(&x, 48_000).unwrap();
        assert!(d.crest_factor.is_none() && d.body_mid_db.is_none() && d.lf_drop_db.is_none());
        assert!(
            d.hf_drop_db.is_none() && d.band_2k_10k_db.is_none() && d.envelope_roughness.is_none()
        );
        assert!(d.q1_peak_ratio.is_none());
        let json = serde_json::to_string(&d).unwrap();
        assert!(
            json.contains("\"crest_factor\":null")
                && !json.contains("NaN")
                && !json.contains("inf")
        );
        // 예전 골든 JSON(새 필드 없음)도 읽힌다
        let old = r#"{"sample_rate_hz":48000,"duration_s":1.0,"peak":1.0,"energy":1.0,"onset_s":0.0,
            "attack_rise_ms":1.0,"spectral_centroid_hz":1.0,"f01_hz":1.0,"mode_peaks":[]}"#;
        let d: Diagnosis = serde_json::from_str(old).unwrap();
        assert!(d.crest_factor.is_none());
    }

    #[test]
    fn bandpass_keeps_in_band_tone() {
        let fs = 48_000.0;
        let x = tone(fs, 4800, |t| sin(TAU * 300.0 * t) + sin(TAU * 5000.0 * t));
        let y = bandpass(&x, fs, 2000.0, 10_000.0);
        let want = tone(fs, 4800, |t| sin(TAU * 5000.0 * t));
        let mid = 1000..3800;
        let err = mid
            .clone()
            .map(|i| (y[i] - want[i]).abs())
            .fold(0.0, f64::max);
        assert!(err < 0.02, "{err}");
        assert!((band_energy(&x, fs, 100.0, 500.0) - 0.05).abs() < 0.002);
    }
}
