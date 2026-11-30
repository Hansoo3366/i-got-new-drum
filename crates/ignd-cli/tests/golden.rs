//! Golden 회귀 테스트 (11.3절). 지표를 허용 오차로 비교하며,
//! `IGND_BLESS=1 cargo test`일 때만 tests/golden/의 지표 스냅샷을 다시 쓴다.
use ignd_core::analysis::{diagnose, Diagnosis};
use ignd_core::render::{render, SolverConfig};
use ignd_core::snare_render::render_snare;
use ignd_core::snare_spec::SnareSpec;
use ignd_core::spec::{Spec, SAMPLE_RATE_HZ};
use std::path::PathBuf;

// 같은 libm을 쓰는 플랫폼 사이의 반올림 차이만 흡수할 만큼 좁다.
const TOL_PEAK: f64 = 1e-3;
const TOL_F01: f64 = 1e-4;
const TOL_CENTROID: f64 = 1e-3;
const TOL_ENERGY: f64 = 1e-3;
const TOL_ATTACK_MS: f64 = 1.5 / 48.0; // 1.5 표본

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden")
}

fn compare(got: &Diagnosis, want: &Diagnosis) -> Vec<String> {
    let mut bad = Vec::new();
    let mut check = |name: &str, g: f64, w: f64, tol: f64| {
        let within = (g - w).abs() <= tol; // NaN이면 거짓이라 실패로 잡힌다
        if !within {
            bad.push(format!("{name}: {g} (기준 {w}, 허용 ±{tol:e})"));
        }
    };
    check("peak", got.peak, want.peak, TOL_PEAK * want.peak);
    check("f01_hz", got.f01_hz, want.f01_hz, TOL_F01 * want.f01_hz);
    check(
        "spectral_centroid_hz",
        got.spectral_centroid_hz,
        want.spectral_centroid_hz,
        TOL_CENTROID * want.spectral_centroid_hz,
    );
    check("energy", got.energy, want.energy, TOL_ENERGY * want.energy);
    check(
        "attack_rise_ms",
        got.attack_rise_ms,
        want.attack_rise_ms,
        TOL_ATTACK_MS,
    );
    bad
}

fn golden(name: &str) {
    let spec_path = dir().join(format!("{name}.spec.json"));
    let want_path = dir().join(format!("{name}.metrics.json"));
    let text = std::fs::read_to_string(spec_path).unwrap();
    let pressure = if text.contains("membrane.snare") {
        render_snare(&SnareSpec::from_json(&text, false).unwrap())
            .unwrap()
            .pressure_pa
    } else {
        let spec = Spec::from_json(&text).unwrap();
        render(&spec, &SolverConfig::default()).unwrap().pressure_pa
    };
    let got = diagnose(&pressure, SAMPLE_RATE_HZ).unwrap();
    if std::env::var("IGND_BLESS").is_ok_and(|v| v == "1") {
        std::fs::write(
            &want_path,
            serde_json::to_string_pretty(&got).unwrap() + "\n",
        )
        .unwrap();
        return;
    }
    let text = std::fs::read_to_string(&want_path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}. IGND_BLESS=1 cargo test로 만드세요",
            want_path.display()
        )
    });
    let want: Diagnosis = serde_json::from_str(&text).unwrap();
    let bad = compare(&got, &want);
    assert!(bad.is_empty(), "{name}:\n{}", bad.join("\n"));
}

#[test]
fn snare_on() {
    golden("snare_on");
}

#[test]
fn snare_off() {
    golden("snare_off");
}

#[test]
fn snare_roll_with_strainer_off() {
    golden("snare_roll");
}

#[test]
fn single_center() {
    golden("single_center");
}

#[test]
fn single_edge() {
    golden("single_edge");
}

#[test]
fn single_soft() {
    golden("single_soft");
}

#[test]
fn comparison_detects_each_metric_drift() {
    let spec =
        Spec::from_json(include_str!("../../../tests/golden/single_soft.spec.json")).unwrap();
    let r = render(&spec, &SolverConfig::default()).unwrap();
    let base = diagnose(&r.pressure_pa, SAMPLE_RATE_HZ).unwrap();
    assert!(compare(&base, &base).is_empty());
    let drift: [fn(&mut Diagnosis); 6] = [
        |d| d.peak *= 1.01,
        |d| d.f01_hz *= 1.001,
        |d| d.spectral_centroid_hz *= 1.01,
        |d| d.energy *= 1.01,
        |d| d.attack_rise_ms += 0.1,
        |d| d.energy = f64::NAN,
    ];
    for f in drift {
        let mut d = base.clone();
        f(&mut d);
        assert_eq!(compare(&d, &base).len(), 1);
    }
}
