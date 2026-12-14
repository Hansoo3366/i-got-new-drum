//! CLI 종단 테스트: 렌더 결정론, diagnose 정확도, 오류 처리.
#![allow(clippy::disallowed_methods)] // 기준값 계산용

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const EXAMPLE: &str = "../../examples/membrane_14in_single.json";

fn ignd(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ignd"))
        .args(args)
        .output()
        .unwrap()
}

fn temp(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn render_ok(spec: &str, out: &Path) {
    let r = ignd(&["render", spec, "-o", out.to_str().unwrap()]);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
}

#[test]
fn same_input_renders_identical_bytes() {
    let (a, b) = (temp("det_a.wav"), temp("det_b.wav"));
    render_ok(EXAMPLE, &a);
    render_ok(EXAMPLE, &b);
    let (x, y) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    assert!(x.len() > 100_000);
    assert!(x == y, "WAV 바이트가 다릅니다");
    let read = |p: &Path| std::fs::read(p.with_extension("manifest.json")).unwrap();
    assert!(read(&a) == read(&b), "manifest 바이트가 다릅니다");
}

#[test]
fn wav_is_48k_24bit_mono_and_manifest_lists_approximations() {
    let out = temp("format.wav");
    render_ok(EXAMPLE, &out);
    let s = hound::WavReader::open(&out).unwrap().spec();
    assert_eq!(
        (s.sample_rate, s.bits_per_sample, s.channels),
        (48_000, 24, 1)
    );
    // 채널 마스크가 1(왼쪽 전면)이면 한쪽 귀에서만 재생될 수 있다. 4는 중앙 전면이다.
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(bytes[40..44], [4, 0, 0, 0]);
    let text = std::fs::read_to_string(out.with_extension("manifest.json")).unwrap();
    let m: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(!m["approximations"].as_array().unwrap().is_empty());
    assert!(!m["not_implemented"].as_array().unwrap().is_empty());
}

#[test]
fn diagnose_reports_f01_within_one_percent_of_analytic() {
    let out = temp("diagnose.wav");
    render_ok(EXAMPLE, &out);
    let r = ignd(&["diagnose", out.to_str().unwrap()]);
    assert!(r.status.success());
    let d: serde_json::Value = serde_json::from_slice(&r.stdout).unwrap();
    // 5.1절 식을 예제 값으로 직접 계산한다.
    let want =
        2.404825557695773 / (2.0 * std::f64::consts::PI * 0.1778) * (3000.0f64 / 0.353).sqrt();
    let got = d["f01_hz"].as_f64().unwrap();
    assert!((got / want - 1.0).abs() < 0.01, "{got} vs {want}");
    for key in ["attack_rise_ms", "spectral_centroid_hz"] {
        assert!(d[key].as_f64().unwrap() > 0.0, "{key}");
    }
    assert!(!d["mode_peaks"].as_array().unwrap().is_empty());
}

#[test]
fn bad_input_fails_without_writing_wav() {
    let spec = std::fs::read_to_string(EXAMPLE).unwrap();
    for (name, text) in [
        ("snare", spec.replace("membrane.single", "membrane.snare")),
        (
            "clip",
            spec.replace("\"speed_m_s\": 3.5", "\"speed_m_s\": 30.0")
                .replace("0.353", "0.05")
                .replace("3000.0", "4000.0"),
        ),
        ("json", "{".to_string()),
    ] {
        let path = temp(&format!("bad_{name}.json"));
        std::fs::write(&path, text).unwrap();
        let out = temp(&format!("bad_{name}.wav"));
        let _ = std::fs::remove_file(&out);
        let r = ignd(&[
            "render",
            path.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ]);
        assert!(!r.status.success(), "{name}");
        assert!(!out.exists(), "{name}");
    }
    // serve는 구현됐다(tests/serve.rs). 잘못된 포트·옵션은 서버를 띄우지 않고 실패한다.
    for bad in [
        &["serve", "--port", "abc"][..],
        &["serve", "--port", "70000"],
        &["serve", "--port"],
        &["serve", "--bogus"],
    ] {
        let r = ignd(bad);
        assert!(!r.status.success(), "{bad:?}");
    }
    assert!(!ignd(&["serv"]).status.success());
}

const SNARE: &str = "../../tests/golden/snare_roll.spec.json";

#[test]
fn snare_renders_identical_bytes_and_records_the_switch_guard() {
    let (a, b) = (temp("snare_a.wav"), temp("snare_b.wav"));
    render_ok(SNARE, &a);
    render_ok(SNARE, &b);
    assert!(std::fs::read(&a).unwrap() == std::fs::read(&b).unwrap());
    let text = std::fs::read_to_string(a.with_extension("manifest.json")).unwrap();
    let other = std::fs::read_to_string(b.with_extension("manifest.json")).unwrap();
    assert!(text == other, "manifest 바이트가 다릅니다");
    let m: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(m["engine"]["gate"], "G1");
    let guard = &m["stats"]["switch_guard"][0];
    assert_eq!(guard["passed"], true);
    assert!(!m["approximations"].as_array().unwrap().is_empty());
}

fn edited(name: &str, edit: impl Fn(&mut serde_json::Value)) -> PathBuf {
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(SNARE).unwrap()).unwrap();
    edit(&mut v);
    let p = temp(name);
    std::fs::write(&p, v.to_string()).unwrap();
    p
}

#[test]
fn unhinged_lifts_the_realistic_limits_but_not_the_numeric_ones() {
    let big = edited("big.json", |v| {
        v["instrument"]["batter"]["area_density_kg_m2"] = 2.0.into();
        v["instrument"]["batter"]["tension_n_per_m"] = 20_000.0.into();
        v["render"]["duration_s"] = 0.05.into();
        v["performance"] = serde_json::json!([
            {"time_s": 0.0, "type": "strike", "position_normalized": [0.0, 0.3], "speed_m_s": 1.0}
        ]);
    });
    let out = temp("big.wav");
    let path = big.to_str().unwrap();
    let r = ignd(&["render", path, "-o", out.to_str().unwrap()]);
    assert!(!r.status.success());
    assert!(String::from_utf8_lossy(&r.stderr).contains("허용 범위"));
    let r = ignd(&["render", path, "-o", out.to_str().unwrap(), "--unhinged"]);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    // 수치 방어선은 unhinged에서도 남는다.
    let bad = edited("negative.json", |v| {
        v["instrument"]["batter"]["tension_n_per_m"] = (-1.0).into();
    });
    let huge = edited("huge.json", |v| {
        v["instrument"]["diameter_m"] = 200.0.into();
    });
    for p in [bad, huge] {
        let r = ignd(&[
            "render",
            p.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--unhinged",
        ]);
        assert!(!r.status.success(), "{}", p.display());
    }
}

#[test]
fn snare_spec_rejects_unknown_fields_and_bad_values() {
    type Edit = fn(&mut serde_json::Value);
    let cases: [(&str, Edit); 6] = [
        ("unknown.json", |v| {
            v["instrument"]["shell"] = "maple".into()
        }),
        ("lug.json", |v| {
            v["instrument"]["batter"]["lug_load_normalized"] = serde_json::json!([0.5, 0.6])
        }),
        ("nostrike.json", |v| {
            v["performance"] = serde_json::json!([])
        }),
        ("outside.json", |v| {
            v["performance"][0]["position_normalized"] = serde_json::json!([0.9, 0.9])
        }),
        ("late.json", |v| v["performance"][0]["time_s"] = 99.0.into()),
        ("event.json", |v| {
            v["performance"][0]["stick"] = "wood_5a".into()
        }),
    ];
    for (name, edit) in cases {
        let p = edited(name, edit);
        let out = temp("bad_snare.wav");
        let _ = std::fs::remove_file(&out);
        let r = ignd(&["render", p.to_str().unwrap(), "-o", out.to_str().unwrap()]);
        assert!(!r.status.success(), "{name}");
        assert!(!out.exists(), "{name}");
    }
}

/// 연구용 프리셋은 manifest에 게이트 미통과와 Dry가 아님을 적고, 화면에도 알린다. 풀스케일이 다르다.
#[test]
fn research_preset_says_it_is_not_a_gate_pass() {
    let text = std::fs::read_to_string("../../examples/snare_research_close_mic.json")
        .unwrap()
        .replace("\"duration_s\": 0.42", "\"duration_s\": 0.06");
    assert!(text.contains("\"duration_s\": 0.06"));
    let spec = temp("preset.json");
    std::fs::write(&spec, text).unwrap();
    let out = temp("preset.wav");
    let r = ignd(&[
        "render",
        spec.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    assert!(String::from_utf8_lossy(&r.stderr).contains("게이트 미통과, 연구용"));
    let m: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out.with_extension("manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(m["preset"]["name"], "research_close_mic");
    assert_eq!(m["preset"]["status"], "게이트 미통과, 연구용");
    assert!(m["output"]["signal"].as_str().unwrap().contains("Dry 아님"));
    assert_eq!(m["output"]["full_scale_pa"], 1000.0);
    let peak = m["stats"]["peak_pressure_pa"].as_f64().unwrap();
    let wav: Vec<i32> = hound::WavReader::open(&out)
        .unwrap()
        .samples::<i32>()
        .map(|s| s.unwrap())
        .collect();
    assert_eq!(wav.len(), 2880);
    let top = wav.iter().map(|v| v.abs()).max().unwrap();
    assert!((f64::from(top) - peak / 1000.0 * 8_388_607.0).abs() <= 1.0);
    // 프리셋이 없는 명세의 manifest에는 preset 키가 없다.
    let plain = temp("preset_plain.wav");
    render_ok(EXAMPLE, &plain);
    let m = std::fs::read_to_string(plain.with_extension("manifest.json")).unwrap();
    assert!(!m.contains("preset"));
}

/// 프리셋 경로도 기본 경로처럼 클릭 Guard를 통과하지 못한 전환을 화면에 경고한다.
/// 끝(0.06 s)을 넘는 전환은 DC를 잴 수 없어 통과로 보지 않는다.
#[test]
fn preset_warns_when_a_switch_fails_the_click_guard() {
    let mut v: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string("../../examples/snare_research_close_mic.json").unwrap(),
    )
    .unwrap();
    v["render"]["duration_s"] = 0.06.into();
    let clean = temp("preset_guard_clean.json");
    std::fs::write(&clean, v.to_string()).unwrap();
    v["performance"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "time_s": 0.03, "type": "set_strainer", "engaged": false }));
    let switched = temp("preset_guard_switch.json");
    std::fs::write(&switched, v.to_string()).unwrap();
    let out = temp("preset_guard.wav");
    let stderr = |spec: &Path| {
        let r = ignd(&[
            "render",
            spec.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ]);
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        String::from_utf8_lossy(&r.stderr).into_owned()
    };
    assert!(!stderr(&clean).contains("클릭 Guard"));
    let warned = stderr(&switched);
    assert!(
        warned.contains("경고: 0.03 s의 스트레이너 전환이 클릭 Guard를 통과하지 못했습니다"),
        "{warned}"
    );
    let m: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out.with_extension("manifest.json")).unwrap(),
    )
    .unwrap();
    let guard = &m["stats"]["switch_guard"][0];
    assert_eq!(guard["passed"], false);
    // 잴 수 없는 DC는 암묵적인 Infinity → null이 아니라 명시적인 None → null이고, 화면에도 그렇게 적는다.
    assert!(guard["dc_ratio"].is_null(), "{guard}");
    assert!(
        guard["jump_ratio"].as_f64().is_some_and(f64::is_finite),
        "{guard}"
    );
    assert!(warned.contains("DC 측정 불가"), "{warned}");
    // manifest를 그대로 읽어 들일 수 있다(Option<f64>로 왕복).
    let back: Option<f64> = serde_json::from_value(guard["dc_ratio"].clone()).unwrap();
    assert_eq!(back, None);
}

fn write_test_wav(path: &Path, spec: hound::WavSpec, x: &[f64]) {
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for v in x {
        for c in 0..spec.channels {
            // 채널 1에만 신호, 나머지는 절반 크기
            let v = if c == 1 || spec.channels == 1 {
                *v
            } else {
                0.5 * v
            };
            match spec.sample_format {
                hound::SampleFormat::Float => w.write_sample(v as f32).unwrap(),
                hound::SampleFormat::Int => {
                    let scale = ((1i64 << (spec.bits_per_sample - 1)) - 1) as f64;
                    w.write_sample((v * scale).round() as i32).unwrap()
                }
            }
        }
    }
    w.finalize().unwrap();
}

fn test_drum(fs: f64) -> Vec<f64> {
    (0..(0.3 * fs) as usize)
        .map(|i| {
            let t = i as f64 / fs;
            0.8 * (-t / 0.08).exp() * (2.0 * std::f64::consts::PI * 190.0 * t).sin()
                + 0.1 * (-t / 0.02).exp() * (2.0 * std::f64::consts::PI * 5100.0 * t).sin()
        })
        .collect()
}

fn json_of(r: &Output) -> serde_json::Value {
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    serde_json::from_slice(&r.stdout).unwrap()
}

/// Stage 4A: diagnose와 compare는 16비트 정수(AVL)와 32비트 float(DRSKit, 여러 채널) WAV를 읽는다.
#[test]
fn diagnose_and_compare_read_16bit_and_float_wavs() {
    let x = test_drum(44_100.0);
    let spec = |channels, bits, fmt| hound::WavSpec {
        channels,
        sample_rate: 44_100,
        bits_per_sample: bits,
        sample_format: fmt,
    };
    let (i16p, f32p, f13p) = (temp("in16.wav"), temp("f32.wav"), temp("f32x3.wav"));
    write_test_wav(&i16p, spec(1, 16, hound::SampleFormat::Int), &x);
    write_test_wav(&f32p, spec(1, 32, hound::SampleFormat::Float), &x);
    write_test_wav(&f13p, spec(3, 32, hound::SampleFormat::Float), &x);
    let a = json_of(&ignd(&["diagnose", i16p.to_str().unwrap()]));
    let b = json_of(&ignd(&["diagnose", f32p.to_str().unwrap()]));
    for d in [&a, &b] {
        assert_eq!(d["sample_rate_hz"], 44_100);
        assert!(
            (d["f01_hz"].as_f64().unwrap() - 190.0).abs() < 2.0,
            "{}",
            d["f01_hz"]
        );
        assert!(d["crest_factor"].as_f64().is_some() && d["envelope_roughness"].as_f64().is_some());
    }
    assert!((a["peak"].as_f64().unwrap() - b["peak"].as_f64().unwrap()).abs() < 1e-4);
    // 여러 채널은 --channel이 필요하다
    let r = ignd(&["diagnose", f13p.to_str().unwrap()]);
    assert!(!r.status.success());
    assert!(String::from_utf8_lossy(&r.stderr).contains("--channel"));
    assert!(
        !ignd(&["diagnose", f13p.to_str().unwrap(), "--channel", "3"])
            .status
            .success()
    );
    assert!(
        !ignd(&["diagnose", f13p.to_str().unwrap(), "--chanel", "1"])
            .status
            .success()
    );
    let c = json_of(&ignd(&[
        "diagnose",
        f13p.to_str().unwrap(),
        "--channel",
        "1",
    ]));
    assert_eq!(c["peak"].as_f64(), b["peak"].as_f64());
    // compare: 같은 신호(float 단일 채널 vs 여러 채널의 채널 1)는 차가 0, 16비트와는 양자화 수준
    let same = json_of(&ignd(&[
        "compare",
        f32p.to_str().unwrap(),
        f13p.to_str().unwrap(),
        "--reference-channel",
        "1",
    ]));
    assert_eq!(same["delta"]["spectral_centroid_hz"].as_f64(), Some(0.0));
    assert_eq!(same["delta"]["hf_drop_db"].as_f64(), Some(0.0));
    let near = json_of(&ignd(&[
        "compare",
        i16p.to_str().unwrap(),
        f32p.to_str().unwrap(),
    ]));
    for k in [
        "f01_hz",
        "body_mid_db",
        "lf_drop_db",
        "band_2k_10k_db",
        "crest_factor",
        "q1_peak_ratio",
    ] {
        let v = near["delta"][k].as_f64().unwrap();
        assert!(v.abs() < 0.01, "{k}: {v}");
    }
    // 채널 0(절반 크기)과 비교해도 RMS 정규화로 차가 거의 0
    let scaled = json_of(&ignd(&[
        "compare",
        f13p.to_str().unwrap(),
        f13p.to_str().unwrap(),
        "--channel",
        "0",
        "--reference-channel",
        "1",
    ]));
    assert!(scaled["delta"]["crest_factor"].as_f64().unwrap().abs() < 1e-6);
}

/// G4-2 시험 3: 방·마이크 명세는 Dry, 마이크 트랙, 믹스, manifest를 쓰고 두 번 렌더하면 바이트까지 같다.
#[test]
fn room_spec_writes_mic_tracks_and_mix_deterministically() {
    let spec = "../../examples/snare_room_studio.json";
    let dirs = [temp("room_a"), temp("room_b")];
    for d in &dirs {
        std::fs::create_dir_all(d).unwrap();
        render_ok(spec, &d.join("studio.wav"));
    }
    let files = [
        "studio.wav",
        "studio.top.wav",
        "studio.bottom.wav",
        "studio.room.wav",
        "studio.mix.wav",
        "studio.manifest.json",
    ];
    for f in files {
        let (a, b) = (
            std::fs::read(dirs[0].join(f)).unwrap(),
            std::fs::read(dirs[1].join(f)).unwrap(),
        );
        assert!(a.len() > 1000 && a == b, "{f}");
    }
    let m: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dirs[0].join("studio.manifest.json")).unwrap(),
    )
    .unwrap();
    let rec = &m["recording"];
    assert_eq!(rec["room"]["preset"], "recording_studio");
    let ids: Vec<&str> = rec["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["top", "bottom", "room"]);
    assert_eq!(rec["tracks"][0]["file"], "studio.top.wav");
    assert_eq!(rec["mix"]["file"], "studio.mix.wav");
    let text = m["approximations"].to_string();
    assert!(text.contains("Image Source Method") && text.contains("점 음원"));
    assert!(!m["not_implemented"].to_string().contains("공간·마이크(G4)"));
}

/// 방이 없는 명세의 manifest에는 recording이 없다(기존 바이트 유지).
#[test]
fn dry_spec_has_no_recording_section() {
    let out = temp("dry_no_room.wav");
    render_ok(SNARE, &out);
    let m: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out.with_extension("manifest.json")).unwrap(),
    )
    .unwrap();
    assert!(m.get("recording").is_none());
    assert!(!out.with_extension("top.wav").exists());
}
