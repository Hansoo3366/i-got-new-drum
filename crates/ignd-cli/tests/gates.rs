//! tests/gates/g2_thresholds.json(6.2절 계측 합격선 스키마)이 읽히고 이름이 실제 지표·함수와 맞는지.
use ignd_core::analysis::diagnose;
use ignd_core::compare::G2Thresholds;

const PATH: &str = "../../tests/gates/g2_thresholds.json";

#[test]
fn g2_thresholds_parse_and_name_real_metrics() {
    let text = std::fs::read_to_string(PATH).unwrap();
    let t = G2Thresholds::from_json(&text).unwrap();
    assert_eq!(t.schema_version, 1);
    assert_eq!(t.range.percentiles, [5.0, 95.0]);
    assert!(t
        .excluded
        .iter()
        .any(|e| e.metric == "initial_pitch_drop_hz"));
    // 범위 판정·보류 지표는 Diagnosis의 필드여야 한다
    let x: Vec<f64> = (0..9600)
        .map(|i| ignd_core::math::sin(0.05 * i as f64))
        .collect();
    let fields = serde_json::to_value(diagnose(&x, 48_000).unwrap()).unwrap();
    for m in t.range.metrics.iter().chain(&t.range.deferred_until_g4) {
        assert!(fields.get(m).is_some(), "Diagnosis에 {m}가 없습니다");
    }
    // 방향 판정의 지표는 Diagnosis 필드이거나 compare/analysis 함수
    for d in &t.direction {
        for m in &d.metrics {
            let known = fields.get(m).is_some()
                || ["overtone_to_fundamental_db", "band_energy_2k_10k"].contains(&m.as_str());
            assert!(known, "{}: {m}", d.id);
        }
        assert!(d.order.len() >= 2);
    }
}

#[test]
fn g2_thresholds_reject_bad_schema() {
    let text = std::fs::read_to_string(PATH).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["direction"][0]["rule"] = "on_greater_than_off".into();
    assert!(G2Thresholds::from_json(&v.to_string()).is_err());
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["range"]["percentiles"] = serde_json::json!([95.0, 5.0]);
    assert!(G2Thresholds::from_json(&v.to_string()).is_err());
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["extra"] = 1.into();
    assert!(G2Thresholds::from_json(&v.to_string()).is_err());
}
