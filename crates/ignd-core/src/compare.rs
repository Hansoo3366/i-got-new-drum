//! 두 신호 비교(G2 A/B 비교기의 계산부)와 PRD 6.2절 방향 판정, 계측 합격선 스키마.
//!
//! 비교: 두 신호를 각자의 2% 온셋(`analysis::onset_index`)에서 자르고, 짧은 쪽 길이(초)로 맞춘 뒤
//! RMS 1로 정규화해 `diagnose`를 돌리고 지표 차(target − reference)를 낸다. 표본율은 달라도 된다.
use crate::analysis::{diagnose, onset_index, Diagnosis};
use crate::math::{log10, sqrt};
use serde::{Deserialize, Serialize};

/// target − reference. 어느 한쪽에서 잴 수 없는 지표는 None.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Deltas {
    pub f01_hz: Option<f64>,
    pub spectral_centroid_hz: f64,
    pub attack_rise_ms: f64,
    pub body_mid_db: Option<f64>,
    pub lf_drop_db: Option<f64>,
    pub hf_drop_db: Option<f64>,
    pub band_2k_10k_db: Option<f64>,
    pub crest_factor: Option<f64>,
    pub q1_peak_ratio: Option<f64>,
    pub envelope_roughness: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompareReport {
    /// 정렬·정규화 뒤 두 신호의 공통 길이 [s]
    pub aligned_duration_s: f64,
    /// 각 신호에서 잘라 낸 온셋 시각 [s]
    pub target_onset_s: f64,
    pub reference_onset_s: f64,
    pub target: Diagnosis,
    pub reference: Diagnosis,
    pub delta: Deltas,
}

fn aligned(x: &[f64], fs: u32, seconds: f64) -> Vec<f64> {
    let n = ((seconds * f64::from(fs)).round() as usize).min(x.len());
    let mut y = x[..n].to_vec();
    let mut sum = 0.0;
    for v in &y {
        sum += v * v;
    }
    let rms = sqrt(sum / n.max(1) as f64);
    if rms > 0.0 {
        for v in &mut y {
            *v /= rms;
        }
    }
    y
}

fn diff(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some(a? - b?)
}

/// `target`과 `reference`를 온셋 정렬·RMS 정규화해 비교한다.
pub fn compare(
    target: &[f64],
    target_fs: u32,
    reference: &[f64],
    reference_fs: u32,
) -> Result<CompareReport, String> {
    if target_fs == 0 || reference_fs == 0 {
        return Err("표본율이 0입니다".into());
    }
    let (ot, or) = (onset_index(target), onset_index(reference));
    let (t, r) = (&target[ot..], &reference[or..]);
    let seconds =
        (t.len() as f64 / f64::from(target_fs)).min(r.len() as f64 / f64::from(reference_fs));
    let (t, r) = (
        aligned(t, target_fs, seconds),
        aligned(r, reference_fs, seconds),
    );
    let a = diagnose(&t, target_fs).map_err(|e| format!("target: {e}"))?;
    let b = diagnose(&r, reference_fs).map_err(|e| format!("reference: {e}"))?;
    let some_f01 = |d: &Diagnosis| (d.f01_hz > 0.0).then_some(d.f01_hz);
    let delta = Deltas {
        f01_hz: diff(some_f01(&a), some_f01(&b)),
        spectral_centroid_hz: a.spectral_centroid_hz - b.spectral_centroid_hz,
        attack_rise_ms: a.attack_rise_ms - b.attack_rise_ms,
        body_mid_db: diff(a.body_mid_db, b.body_mid_db),
        lf_drop_db: diff(a.lf_drop_db, b.lf_drop_db),
        hf_drop_db: diff(a.hf_drop_db, b.hf_drop_db),
        band_2k_10k_db: diff(a.band_2k_10k_db, b.band_2k_10k_db),
        crest_factor: diff(a.crest_factor, b.crest_factor),
        q1_peak_ratio: diff(a.q1_peak_ratio, b.q1_peak_ratio),
        envelope_roughness: diff(a.envelope_roughness, b.envelope_roughness),
    };
    Ok(CompareReport {
        aligned_duration_s: seconds,
        target_onset_s: ot as f64 / f64::from(target_fs),
        reference_onset_s: or as f64 / f64::from(reference_fs),
        target: a,
        reference: b,
        delta,
    })
}

/// 값이 둘 이상이고 엄격히 증가하며 모두 유한하면 참
pub fn strictly_increasing(v: &[f64]) -> bool {
    v.len() >= 2 && v.iter().all(|x| x.is_finite()) && v.windows(2).all(|w| w[1] > w[0])
}

/// 6.2절 방향 판정 1: 강약(약 → 중 → 강)에 따라 센트로이드와 와이어 에너지 비율이 모두 단조 증가
pub fn judge_dynamics(centroid_soft_to_hard: &[f64], wire_ratio_soft_to_hard: &[f64]) -> bool {
    centroid_soft_to_hard.len() == wire_ratio_soft_to_hard.len()
        && strictly_increasing(centroid_soft_to_hard)
        && strictly_increasing(wire_ratio_soft_to_hard)
}

/// 6.2절 방향 판정 2: 타격 위치(중앙 → 가장자리)에 따라 고차 모드 에너지 비가 단조 증가
pub fn judge_position(overtone_ratio_center_to_edge: &[f64]) -> bool {
    strictly_increasing(overtone_ratio_center_to_edge)
}

/// 6.2절 방향 판정 3: 스트레이너 ON의 2–10 kHz 에너지가 OFF보다 큼
pub fn judge_strainer(hf_energy_on: f64, hf_energy_off: f64) -> bool {
    hf_energy_on.is_finite() && hf_energy_off.is_finite() && hf_energy_on > hf_energy_off
}

/// 기본음 대비 고차 모드 에너지 비 [dB]: f01보다 5% 넘게 높은 모드 피크들의 파워 합 ÷ f01 피크의 파워.
/// 모드 피크 레벨(`ModePeak::level_db`)로 계산한다. f01이나 고차 피크가 없으면 None.
pub fn overtone_to_fundamental_db(d: &Diagnosis) -> Option<f64> {
    let f01 = d
        .mode_peaks
        .iter()
        .find(|p| p.hz == d.f01_hz && d.f01_hz > 0.0)?;
    let power = |db: f64| crate::math::exp(db / 10.0 * core::f64::consts::LN_10);
    let mut over = 0.0;
    for p in d.mode_peaks.iter().filter(|p| p.hz > 1.05 * d.f01_hz) {
        over += power(p.level_db);
    }
    (over > 0.0).then(|| 10.0 * log10(over / power(f01.level_db)))
}

/// `tests/gates/g2_thresholds.json`의 스키마(6.2절 계측 합격선, G2 보정 시작 전에 동결)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct G2Thresholds {
    pub schema_version: u32,
    /// 동결 여부. 동결 뒤에는 바꾸지 않고, 바꾸면 사유를 experiments/log.md에 남긴다.
    pub frozen: bool,
    pub note: String,
    pub direction: Vec<DirectionRule>,
    pub range: RangeRule,
    pub excluded: Vec<Excluded>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectionRule {
    /// `dynamics` | `position` | `strainer`
    pub id: String,
    /// 판정에 쓰는 Diagnosis 필드나 함수 이름
    pub metrics: Vec<String>,
    /// 조건의 순서(예: 약, 중, 강)
    pub order: Vec<String>,
    /// `strictly_increasing` | `on_greater_than_off`
    pub rule: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeRule {
    /// 참조 녹음 분포의 [하한, 상한] 백분위
    pub percentiles: [f64; 2],
    pub reference: String,
    pub metrics: Vec<String>,
    /// G4 이후에 판정할 지표(근접 마이크 착색에 민감)
    pub deferred_until_g4: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Excluded {
    pub metric: String,
    pub reason: String,
}

impl G2Thresholds {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let t: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        t.validate()?;
        Ok(t)
    }

    /// 판정 이름·규칙·백분위가 이 모듈의 함수와 맞는지
    pub fn validate(&self) -> Result<(), String> {
        let known = [
            ("dynamics", "strictly_increasing"),
            ("position", "strictly_increasing"),
            ("strainer", "on_greater_than_off"),
        ];
        for (id, rule) in known {
            match self.direction.iter().find(|d| d.id == id) {
                Some(d) if d.rule == rule => {}
                Some(d) => {
                    return Err(format!(
                        "방향 판정 {id}의 규칙이 {}입니다({rule}여야 함)",
                        d.rule
                    ))
                }
                None => return Err(format!("방향 판정 {id}가 없습니다")),
            }
        }
        if self.direction.len() != known.len() {
            return Err("알 수 없는 방향 판정이 있습니다".into());
        }
        let [lo, hi] = self.range.percentiles;
        if !(0.0..hi).contains(&lo) || hi > 100.0 {
            return Err(format!("백분위 범위가 잘못됐습니다: [{lo}, {hi}]"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{exp, sin, PI};

    fn drum(fs: f64, seconds: f64) -> Vec<f64> {
        (0..(fs * seconds) as usize)
            .map(|i| {
                let t = i as f64 / fs;
                exp(-t / 0.08) * (sin(2.0 * PI * 190.0 * t) + 0.3 * sin(2.0 * PI * 437.0 * t))
                    + 0.2 * exp(-t / 0.02) * sin(2.0 * PI * 5100.0 * t)
            })
            .collect()
    }

    fn zero(d: &Deltas) {
        assert_eq!(d.f01_hz, Some(0.0));
        assert_eq!(d.spectral_centroid_hz, 0.0);
        for v in [
            d.body_mid_db,
            d.lf_drop_db,
            d.hf_drop_db,
            d.band_2k_10k_db,
            d.crest_factor,
            d.q1_peak_ratio,
            d.envelope_roughness,
        ] {
            assert_eq!(v, Some(0.0));
        }
    }

    #[test]
    fn same_signal_has_zero_deltas() {
        let x = drum(48_000.0, 0.3);
        let r = compare(&x, 48_000, &x, 48_000).unwrap();
        zero(&r.delta);
        assert!(r.target.crest_factor.is_some());
    }

    /// 앞에 무음(과 2%보다 작은 잡음)을 붙이고 크기를 바꿔도 정렬·정규화 뒤 차가 0
    #[test]
    fn delayed_and_scaled_signal_aligns() {
        let x = drum(48_000.0, 0.3);
        let mut y: Vec<f64> = (0..1234).map(|i| 1e-3 * sin(0.37 * i as f64)).collect();
        y.extend(x.iter().map(|v| 3.0 * v));
        let r = compare(&y, 48_000, &x, 48_000).unwrap();
        assert!(
            (r.target_onset_s - 1234.0 / 48_000.0).abs() < 1e-3,
            "{}",
            r.target_onset_s
        );
        let d = &r.delta;
        assert!(d.f01_hz.unwrap().abs() < 1e-9);
        assert!(
            d.spectral_centroid_hz.abs() < 1e-6,
            "{}",
            d.spectral_centroid_hz
        );
        for v in [d.body_mid_db, d.lf_drop_db, d.hf_drop_db, d.band_2k_10k_db] {
            assert!(v.unwrap().abs() < 1e-9, "{v:?}");
        }
        for v in [d.crest_factor, d.q1_peak_ratio, d.envelope_roughness] {
            assert!(v.unwrap().abs() < 1e-9, "{v:?}");
        }
        // 지연 없이 크기만 다르면 비트 단위가 아니어도 같다
        let z: Vec<f64> = x.iter().map(|v| 0.25 * v).collect();
        let r = compare(&z, 48_000, &x, 48_000).unwrap();
        assert!(r.delta.crest_factor.unwrap().abs() < 1e-9);
    }

    #[test]
    fn different_signals_have_signed_deltas() {
        let x = drum(48_000.0, 0.3);
        let bright: Vec<f64> = x
            .iter()
            .enumerate()
            .map(|(i, v)| {
                v + 0.3 * sin(2.0 * PI * 6000.0 * i as f64 / 48_000.0) * exp(-(i as f64) / 4800.0)
            })
            .collect();
        let r = compare(&bright, 48_000, &x, 48_000).unwrap();
        assert!(r.delta.spectral_centroid_hz > 0.0);
        assert!(r.delta.band_2k_10k_db.unwrap() > 0.0);
    }

    #[test]
    fn direction_judgments() {
        assert!(strictly_increasing(&[1.0, 2.0, 3.0]));
        assert!(!strictly_increasing(&[1.0, 1.0, 3.0]));
        assert!(!strictly_increasing(&[1.0]));
        assert!(!strictly_increasing(&[1.0, f64::NAN]));
        assert!(judge_dynamics(
            &[800.0, 900.0, 1100.0],
            &[-20.0, -15.0, -12.0]
        ));
        assert!(!judge_dynamics(
            &[800.0, 900.0, 1100.0],
            &[-20.0, -21.0, -12.0]
        ));
        assert!(!judge_dynamics(&[800.0, 900.0], &[-20.0, -15.0, -12.0]));
        assert!(judge_position(&[-10.0, -6.0, -2.0]));
        assert!(!judge_position(&[-10.0, -12.0, -2.0]));
        assert!(judge_strainer(2.0, 1.0));
        assert!(!judge_strainer(1.0, 1.0));
        assert!(!judge_strainer(f64::NAN, 1.0));
    }

    #[test]
    fn overtone_ratio_from_mode_peaks() {
        let d = diagnose(&drum(48_000.0, 0.5), 48_000).unwrap();
        let r = overtone_to_fundamental_db(&d).unwrap();
        // 437 Hz는 190 Hz보다 0.3배 진폭: 약 −10.5 dB(같은 감쇠라 창 영향이 같음). 5.1 kHz는 빨리 죽음.
        assert!((r - 20.0 * log10(0.3)).abs() < 1.0, "{r}");
    }
}
