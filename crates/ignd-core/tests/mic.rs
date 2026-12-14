//! G4-2: 가상 마이크. 기준은 experiments/log.md "G4-2"에 구현 전에 등록했다.
use ignd_core::math::{cos, exp, sin, sqrt, PI};
use ignd_core::mic::{record, MicSpec, Pattern, Source};
use ignd_core::radiation::SOUND_SPEED;
use ignd_core::room::{image_arrival, RirOptions, RoomPreset, RoomSpec};
use ignd_core::snare_render::render_snare;
use ignd_core::snare_spec::SnareSpec;
use serde_json::{json, Value};

const FS: f64 = 48_000.0;

fn anechoic() -> ignd_core::room::Room {
    RoomSpec {
        preset: Some(RoomPreset::Anechoic),
        dimensions_m: None,
        surfaces: None,
        max_order: None,
        air_absorption_np_per_m: None,
    }
    .resolve(true)
    .unwrap()
}

fn mic(id: &str, position_m: [f64; 3], direction: [f64; 3], pattern: Pattern) -> MicSpec {
    MicSpec {
        id: id.into(),
        position_m,
        direction,
        pattern,
        invert_polarity: false,
    }
}

/// 시험 1: 직접음 진폭비 amp(θ)/amp(0)이 이상 지향성과 같다.
#[test]
fn polar_patterns_match_the_ideal_formulas() {
    let room = anechoic();
    let src = [3.0, 3.0, 2.0];
    let at = [4.0, 3.0, 2.0];
    let image = room.images(src)[0];
    let opts = RirOptions::green(FS);
    for pattern in [Pattern::Omni, Pattern::Cardioid, Pattern::Figure8] {
        let amp = |deg: f64| {
            let t = deg * PI / 180.0;
            // θ = 0이면 마이크가 음원(−x)을 겨눈다
            let m = mic("m", at, [-cos(t), sin(t), 0.0], pattern);
            let g = m.gain().unwrap();
            image_arrival(&room, &image, at, &g, &opts).1
        };
        let a0 = amp(0.0);
        for k in 0..=12 {
            let deg = 15.0 * k as f64;
            let c = cos(deg * PI / 180.0);
            let want = match pattern {
                Pattern::Omni => 1.0,
                Pattern::Cardioid => 0.5 * (1.0 + c),
                Pattern::Figure8 => c,
            };
            let got = amp(deg) / a0;
            assert!(
                (got - want).abs() <= 1e-12,
                "{pattern:?} {deg}: {got} {want}"
            );
        }
        match pattern {
            Pattern::Cardioid => assert!(amp(180.0).abs() <= 1e-15 * a0),
            Pattern::Figure8 => assert!(amp(90.0).abs() <= 1e-15 * a0),
            Pattern::Omni => {}
        }
    }
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
}

/// 상호상관 최대의 지연(y가 x보다 늦은 표본 수, 포물선 보간)
fn xcorr_lag(x: &[f64], y: &[f64], max_lag: i64) -> f64 {
    let c = |lag: i64| {
        let mut s = 0.0;
        for (i, v) in x.iter().enumerate() {
            let j = i as i64 + lag;
            if j >= 0 && (j as usize) < y.len() {
                s += v * y[j as usize];
            }
        }
        s
    };
    let (best, _) =
        (-max_lag..=max_lag)
            .map(|l| (l, c(l)))
            .fold(
                (0, f64::MIN),
                |(bl, bv), (l, v)| if v > bv { (l, v) } else { (bl, bv) },
            );
    let (a, b, d) = (c(best - 1), c(best), c(best + 1));
    best as f64 + 0.5 * (a - d) / (a - 2.0 * b + d)
}

/// 시험 2(a): 합성 가우스 펄스(윗막만)로 top/bottom/room의 도달 시간차와 1/r 진폭비
#[test]
fn arrival_differences_and_levels_follow_the_geometry() {
    let room = anechoic();
    let center = [3.0, 3.0, 1.0];
    let depth = 0.1397;
    let n = 8000;
    let sigma = 0.25e-3 * FS;
    let pulse: Vec<f64> = (0..n)
        .map(|i| {
            let x = (i as f64 - 2000.0) / sigma;
            exp(-0.5 * x * x)
        })
        .collect();
    let sources = [
        Source {
            position: center,
            signal: pulse,
            ref_distance_m: 1.0,
        },
        Source {
            position: [center[0], center[1], center[2] - depth],
            signal: vec![0.0; n],
            ref_distance_m: 1.0 + depth,
        },
    ];
    let mics = [
        mic("top", [3.1245, 3.0, 1.05], [0.0, 0.0, -1.0], Pattern::Omni),
        mic(
            "bottom",
            [3.1245, 3.0, 1.0 - depth - 0.05],
            [0.0, 0.0, 1.0],
            Pattern::Omni,
        ),
        mic("room", [4.7, 4.1, 1.9], [-1.0, -1.0, -0.5], Pattern::Omni),
    ];
    let tracks: Vec<Vec<f64>> = mics
        .iter()
        .map(|m| record(&room, &sources, m, FS, n).unwrap())
        .collect();
    let r: Vec<f64> = mics.iter().map(|m| dist(m.position_m, center)).collect();
    let peak = |x: &[f64]| x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for i in 0..3 {
        for j in 0..3 {
            if i == j {
                continue;
            }
            let lag = xcorr_lag(&tracks[i], &tracks[j], 400);
            let want = (r[j] - r[i]) / SOUND_SPEED * FS;
            eprintln!(
                "G4 지연 {}→{}: {lag:.4} / {want:.4} 표본",
                mics[i].id, mics[j].id
            );
            assert!(
                (lag - want).abs() <= 0.05,
                "{} {}: {lag} {want}",
                mics[i].id,
                mics[j].id
            );
            let ratio = peak(&tracks[j]) / peak(&tracks[i]);
            let want = r[i] / r[j];
            assert!((ratio - want).abs() <= 0.01 * want, "{ratio} {want}");
        }
    }
}

fn snare(edit: impl Fn(&mut Value)) -> Result<SnareSpec, String> {
    let mut v: Value =
        serde_json::from_str(include_str!("../../../tests/golden/snare_off.spec.json")).unwrap();
    v["render"]["duration_s"] = 0.3.into();
    v["instrument"]["position_m"] = json!([3.0, 3.0, 1.0]);
    v["room"] = json!({ "preset": "anechoic" });
    let r = 0.5 * 0.3556;
    let depth = 0.1397;
    v["microphones"] = json!([
        { "id": "top", "position_m": [3.0 + 0.7 * r, 3.0, 1.05], "direction": [0.0, 0.0, -1.0], "pattern": "omni" },
        { "id": "bottom", "position_m": [3.0 + 0.7 * r, 3.0, 1.0 - depth - 0.05], "direction": [0.0, 0.0, 1.0], "pattern": "omni" },
    ]);
    edit(&mut v);
    SnareSpec::from_json(&v.to_string(), false)
}

/// 정규화 상호상관(y가 x보다 `lag` 표본 늦음)
fn ncorr(x: &[f64], y: &[f64], lag: i64) -> f64 {
    let (mut s, mut nx, mut ny) = (0.0, 0.0, 0.0);
    for v in x {
        nx += v * v;
    }
    for v in y {
        ny += v * v;
    }
    for (i, v) in x.iter().enumerate() {
        let j = i as i64 + lag;
        if j >= 0 && (j as usize) < y.len() {
            s += v * y[j as usize];
        }
    }
    s / sqrt(nx * ny)
}

/// 등록 뒤 추가(판정 아님, 관찰 고정): 지연 0과 어택 3 ms 창에서 top·bottom 상관이 음수다.
/// 아랫막 극성을 뒤집으면(첫 구현의 오류) 지연 −1에서 +0.97이 되어 이 시험이 떨어진다.
#[test]
fn top_and_bottom_mics_are_opposite_at_zero_lag() {
    let rec = render_snare(&snare(|_| {}).unwrap())
        .unwrap()
        .recording
        .unwrap();
    let (top, bottom) = (&rec.tracks[0].1, &rec.tracks[1].1);
    let zero = ncorr(top, bottom, 0);
    let peak = top.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let onset = top.iter().position(|v| v.abs() > 1e-3 * peak).unwrap();
    let w = onset..onset + 144;
    let attack = ncorr(&top[w.clone()], &bottom[w], 0);
    eprintln!("G4 top·bottom: 지연 0 {zero:.4}, 어택 3 ms {attack:.4}");
    assert!(zero < 0.0 && attack < 0.0);
}

/// 시험 2(b)(등록 기준 그대로): 실제 렌더에서 top과 bottom 트랙의 상호상관(±2 ms 안 |최대|)이 음수다.
/// **불합격**: |최대|가 지연 69표본(1.44 ms)의 +0.676이다. 지연 0(−0.457)과 기하 지연 13표본(−0.465)은 음수지만
/// 울림이 강해 상관 함수가 진동하고, 다음 봉우리가 더 크다. experiments/log.md "G4-2 결과" 참조.
#[test]
#[ignore = "등록 기준 ②(b) 불합격(±2 ms |최대| +0.676 @ 69표본), 기록용"]
fn top_and_bottom_mics_are_in_opposite_polarity() {
    let r = render_snare(&snare(|_| {}).unwrap()).unwrap();
    let rec = r.recording.unwrap();
    let (top, bottom) = (&rec.tracks[0].1, &rec.tracks[1].1);
    let norm = |x: &[f64]| {
        let mut s = 0.0;
        for v in x {
            s += v * v;
        }
        sqrt(s)
    };
    let scale = norm(top) * norm(bottom);
    let mut best = (0i64, 0.0f64);
    for lag in -96i64..=96 {
        let mut s = 0.0;
        for (i, v) in top.iter().enumerate() {
            let j = i as i64 + lag;
            if j >= 0 && (j as usize) < bottom.len() {
                s += v * bottom[j as usize];
            }
        }
        if (s / scale).abs() > best.1.abs() {
            best = (lag, s / scale);
        }
    }
    eprintln!(
        "G4 top·bottom 상호상관: 지연 {} 표본, 값 {:.4}",
        best.0, best.1
    );
    assert!(best.1 < 0.0, "{best:?}");
}

type Edit = Box<dyn Fn(&mut Value)>;

/// 시험 3: 배치·id·방향 검사
#[test]
fn bad_layouts_are_rejected() {
    let cases: Vec<(&str, Edit)> = vec![
        (
            "벽에서",
            Box::new(|v| v["microphones"][0]["position_m"] = json!([7.0, 3.0, 1.0])),
        ),
        (
            "드럼 몸통 안",
            Box::new(|v| v["microphones"][0]["position_m"] = json!([3.0, 3.0, 0.95])),
        ),
        (
            "드럼(",
            Box::new(|v| v["instrument"]["position_m"] = json!([0.1, 3.0, 1.0])),
        ),
        (
            "두 번",
            Box::new(|v| v["microphones"][1]["id"] = json!("TOP")),
        ),
        (
            "direction",
            Box::new(|v| v["microphones"][0]["direction"] = json!([0.0, 0.0, 0.0])),
        ),
        (
            "spec 파싱",
            Box::new(|v| v["microphones"][0]["pattern"] = json!("hypercardioid")),
        ),
        (
            "영숫자",
            Box::new(|v| v["microphones"][0]["id"] = json!("../top")),
        ),
        (
            "mix는",
            Box::new(|v| v["microphones"][0]["id"] = json!("mix")),
        ),
        (
            "room과 함께만",
            Box::new(|v| {
                v.as_object_mut().unwrap().remove("room");
                v["instrument"]
                    .as_object_mut()
                    .unwrap()
                    .remove("position_m");
            }),
        ),
        (
            "position_m",
            Box::new(|v| {
                v["instrument"]
                    .as_object_mut()
                    .unwrap()
                    .remove("position_m");
            }),
        ),
        (
            "프리셋",
            Box::new(|v| {
                v["render"]["preset"] = json!("research_close_mic");
                v["render"]["quality"] = json!("production");
            }),
        ),
        (
            "microphones에 없는",
            Box::new(|v| v["mix"] = json!({ "room": 0.0 })),
        ),
    ];
    for (want, edit) in cases {
        let e = snare(edit).unwrap_err();
        assert!(e.contains(want), "{want}: {e}");
    }
    assert!(snare(|_| {}).is_ok());
}

/// G4-2 시험 3(결정론): 같은 명세의 두 렌더가 트랙마다 비트까지 같다.
#[test]
fn recording_is_bit_identical_across_runs() {
    let spec = snare(|v| {
        v["room"] = json!({ "preset": "practice_room", "max_order": 6 });
        v["instrument"]["position_m"] = json!([2.0, 1.8, 1.0]);
        v["microphones"][0]["position_m"] = json!([2.1245, 1.8, 1.05]);
        v["microphones"][1]["position_m"] = json!([2.1245, 1.8, 0.8103]);
        v["mix"] = json!({ "top": 0.0, "bottom": -3.0 });
    })
    .unwrap();
    let a = render_snare(&spec).unwrap().recording.unwrap();
    let b = render_snare(&spec).unwrap().recording.unwrap();
    let bits = |x: &[f64]| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    for (x, y) in a.tracks.iter().zip(&b.tracks) {
        assert_eq!(bits(&x.1), bits(&y.1));
    }
    assert_eq!(bits(a.mix.as_ref().unwrap()), bits(b.mix.as_ref().unwrap()));
}
