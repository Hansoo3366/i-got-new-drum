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

/// 합격선은 동결됐고, 범위 판정의 모든 지표에 유한한 [lo, hi](lo < hi)가 있다.
#[test]
fn g2_thresholds_are_frozen_with_finite_bounds() {
    let t = G2Thresholds::from_json(&std::fs::read_to_string(PATH).unwrap()).unwrap();
    assert!(t.frozen);
    assert_eq!(
        t.range.calibration_set,
        "tests/gates/g2_split.json#threshold_calibration"
    );
    assert!(t.range.percentile_definition.contains("선형 보간"));
    for m in &t.range.metrics {
        let b = t
            .range
            .bounds
            .get(m)
            .unwrap_or_else(|| panic!("{m}에 bounds가 없습니다"));
        assert!(
            b.lo.is_finite() && b.hi.is_finite() && b.lo < b.hi,
            "{m}: {b:?}"
        );
        assert!(
            b.min <= b.lo && b.lo <= b.p50 && b.p50 <= b.hi && b.hi <= b.max,
            "{m}: {b:?}"
        );
        assert_eq!(b.n, 35, "{m}");
    }
    // 동결된 합격선에서 bounds 하나를 지우면 거절
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(PATH).unwrap()).unwrap();
    v["range"]["bounds"]
        .as_object_mut()
        .unwrap()
        .remove("crest_factor");
    assert!(G2Thresholds::from_json(&v.to_string()).is_err());
}

const SPLIT: &str = "../../tests/gates/g2_split.json";

/// 3분할은 서로 겹치지 않고(경로·해시 모두), 59파일을 모두 덮고, PorkpieSnare는 전부 봉인 holdout이다.
#[test]
fn g2_split_sets_are_disjoint_and_holdout_is_sealed() {
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(SPLIT).unwrap()).unwrap();
    let sets = ["sealed_holdout", "validation", "threshold_calibration"];
    let mut paths = std::collections::HashSet::new();
    let mut hashes = std::collections::HashSet::new();
    for (name, want) in sets.iter().zip([15, 9, 35]) {
        let list = v[name].as_array().unwrap();
        assert_eq!(list.len(), want, "{name}");
        for e in list {
            let p = e["path"].as_str().unwrap();
            let h = e["sha256"].as_str().unwrap();
            assert!(
                h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit()),
                "{p}"
            );
            assert!(paths.insert(p.to_string()), "{p}가 두 집단에 있습니다");
            assert!(hashes.insert(h.to_string()), "{p}의 해시가 겹칩니다");
            match e["source"].as_str().unwrap() {
                "drskit" => assert_eq!(e["channel"], 9, "{p}"),
                "avl" => assert!(e["channel"].is_null(), "{p}"),
                s => panic!("모르는 출처 {s}"),
            }
            // Porkpie(학습에 없는 드럼)는 봉인 holdout에만 있다
            assert!(!p.contains("Porkpie") || *name == "sealed_holdout", "{p}");
        }
    }
    assert_eq!(paths.len(), 59);
    let dr_hold = v["sealed_holdout"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["source"] == "drskit")
        .count();
    assert_eq!(dr_hold, 5);
    let porkpie = paths.iter().filter(|p| p.contains("Porkpie")).count();
    assert_eq!(porkpie, 10);
}
