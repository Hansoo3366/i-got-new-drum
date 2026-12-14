//! G3-2: `ignd hill-climb` 종단 시험. 기준은 experiments/log.md "G3-2"에 구현 전에 등록했다.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const GOLDEN: &str = "../../tests/golden/snare_off.spec.json";

fn ignd(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ignd"))
        .args(args)
        .output()
        .unwrap()
}

fn temp(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn ok(o: &Output) -> String {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout.clone()).unwrap()
}

/// `snare_off`을 0.3 s로 줄이고 윗막 장력을 바꾼 명세를 쓴다.
fn spec(name: &str, batter: f64) -> PathBuf {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(GOLDEN).unwrap()).unwrap();
    v["render"]["duration_s"] = 0.3.into();
    v["instrument"]["batter"]["tension_n_per_m"] = batter.into();
    let p = temp(name);
    std::fs::write(&p, v.to_string()).unwrap();
    p
}

/// 그 장력의 렌더를 `diagnose`로 잰 지표
fn measured(name: &str, batter: f64) -> Value {
    let s = spec(&format!("{name}.spec.json"), batter);
    let wav = temp(&format!("{name}.wav"));
    ok(&ignd(&[
        "render",
        s.to_str().unwrap(),
        "-o",
        wav.to_str().unwrap(),
    ]));
    serde_json::from_str(&ok(&ignd(&["diagnose", wav.to_str().unwrap()]))).unwrap()
}

fn climb(target: &Value, base: &Path, out: &Path) -> (String, Value, Value) {
    let t = out.with_extension("target.json");
    std::fs::write(&t, target.to_string()).unwrap();
    let stdout = ok(&ignd(&[
        "hill-climb",
        t.to_str().unwrap(),
        base.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]));
    let read = |p: &Path| serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    (
        stdout,
        read(out),
        read(&out.with_extension("hill-climb.json")),
    )
}

/// 시험 1·2: 3000 N/m에서 출발해 3450 N/m 렌더의 f01·센트로이드로 수렴하고, 두 번 돌리면 바이트까지 같다.
#[test]
fn hill_climb_converges_and_is_deterministic() {
    let m = measured("hc_goal", 3450.0);
    let target = json!({
        "metrics": {
            "f01_hz": {"target": m["f01_hz"]},
            "spectral_centroid_hz": {"target": m["spectral_centroid_hz"]},
        },
        "params": ["instrument.batter.tension_n_per_m"],
        "step": 0.1,
        "min_step": 0.01,
    });
    let base = spec("hc_base.spec.json", 3000.0);
    let (a, b) = (temp("hc_a.spec.json"), temp("hc_b.spec.json"));
    let (stdout, out, log) = climb(&target, &base, &a);
    let initial = log["initial"]["loss"].as_f64().unwrap();
    let last = log["final"]["loss"].as_f64().unwrap();
    assert!(last <= 0.05 * initial, "{last} {initial}\n{stdout}");
    let t = out["instrument"]["batter"]["tension_n_per_m"]
        .as_f64()
        .unwrap();
    assert!((t - 3450.0).abs() <= 0.03 * 3450.0, "{t}");
    let mut prev = initial;
    for s in log["steps"].as_array().unwrap() {
        if s["verdict"] == "채택" {
            let l = s["best_loss"].as_f64().unwrap();
            assert!(l < prev, "{s}");
            prev = l;
        }
    }
    assert!(stdout.contains("채택"));
    climb(&target, &base, &b);
    for (x, y) in [
        (a.clone(), b.clone()),
        (
            a.with_extension("hill-climb.json"),
            b.with_extension("hill-climb.json"),
        ),
    ] {
        assert!(
            std::fs::read(&x).unwrap() == std::fs::read(&y).unwrap(),
            "{} 바이트가 다릅니다",
            x.display()
        );
    }
}

/// 시험 3: 9500 N/m에서 9900 N/m의 f01을 쫓으면 +10% 후보(10450)가 Guard 5로 기각·롤백되고, 결과는 범위 안이다.
#[test]
fn hill_climb_rejects_guard_5_violations() {
    let m = measured("hc_hi_goal", 9900.0);
    let target = json!({
        "metrics": {"f01_hz": {"target": m["f01_hz"]}},
        "params": ["instrument.batter.tension_n_per_m"],
        "step": 0.1,
        "min_step": 0.02,
    });
    let base = spec("hc_hi_base.spec.json", 9500.0);
    let out = temp("hc_hi.spec.json");
    let (stdout, spec_out, log) = climb(&target, &base, &out);
    let first = &log["steps"][0];
    assert_eq!(first["verdict"], "기각", "{stdout}");
    assert_eq!(first["guard"], 5, "{first}");
    assert!((first["to"].as_f64().unwrap() - 10450.0).abs() < 1e-6);
    assert!(stdout.contains("기각(Guard 5"), "{stdout}");
    let t = spec_out["instrument"]["batter"]["tension_n_per_m"]
        .as_f64()
        .unwrap();
    assert!(t <= 10_000.0 && t > 9500.0, "{t}");
    // 최종 명세는 realistic 검사를 통과해 그대로 렌더된다.
    ok(&ignd(&[
        "render",
        out.to_str().unwrap(),
        "-o",
        temp("hc_hi.wav").to_str().unwrap(),
    ]));
    assert!(log["rejected_by_guard"].as_u64().unwrap() >= 1);
}

/// 시험 5: 화이트리스트 밖 파라미터는 렌더 전에 오류다.
#[test]
fn hill_climb_refuses_parameters_outside_the_whitelist() {
    let target = json!({
        "metrics": {"f01_hz": {"target": 240.0}},
        "params": ["render.duration_s"],
    });
    let t = temp("hc_bad.target.json");
    std::fs::write(&t, target.to_string()).unwrap();
    let o = ignd(&[
        "hill-climb",
        t.to_str().unwrap(),
        GOLDEN,
        "-o",
        temp("hc_bad.spec.json").to_str().unwrap(),
    ]);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("탐색할 수 없는 파라미터"));
}
