//! G4-1: 직육면체 ISM RIR. 기준은 experiments/log.md "G4-1"에 구현 전에 등록했다.
use ignd_core::math::{exp, sqrt, PI};
use ignd_core::radiation::SOUND_SPEED;
use ignd_core::room::{
    decay, delay_tap, rir, RirOptions, Room, RoomPreset, RoomSpec, AIR_ABSORPTION_NP_PER_M,
    SINC_HALF,
};

const FS: f64 = 48_000.0;

fn omni(_: [f64; 3]) -> f64 {
    1.0
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
}

fn room(alpha: [f64; 6], order: usize) -> Room {
    Room {
        dimensions_m: [7.0, 5.0, 3.2],
        alpha,
        max_order: order,
        air_absorption_np_per_m: AIR_ABSORPTION_NP_PER_M,
    }
}

/// 창 sinc 합으로 만든 기대 RIR(`lead`는 시험 대상과 같게)
fn expected(arrivals: &[(f64, f64)], lead: usize, len: usize) -> Vec<f64> {
    let mut h = vec![0.0; len];
    for (t, a) in arrivals {
        let mu = t * FS;
        for (i, v) in h.iter_mut().enumerate() {
            *v += a * delay_tap(i as f64 - lead as f64, mu);
        }
    }
    h
}

fn max_abs(x: &[f64]) -> f64 {
    x.iter().fold(0.0f64, |m, v| m.max(v.abs()))
}

/// 시험 1: 직접음의 도달 시간 d/c와 1/r 감쇠
#[test]
fn direct_sound_arrives_at_d_over_c_with_one_over_r() {
    let r = room([0.3; 6], 0);
    let (src, mic) = ([2.0, 3.0, 1.5], [5.0, 4.0, 1.2]);
    let d = dist(src, mic);
    let a = exp(-AIR_ABSORPTION_NP_PER_M * d) / (4.0 * PI * d);
    let out = rir(&r, src, mic, &omni, &RirOptions::green(FS));
    // (a) 창 sinc 하나와 모든 탭에서 같다
    let want = expected(&[(d / SOUND_SPEED, a)], out.lead, out.h.len());
    for (x, y) in out.h.iter().zip(&want) {
        assert!((x - y).abs() <= 1e-12 * a, "{x} {y}");
    }
    // 봉우리는 d/c 표본 근처
    let peak = out
        .h
        .iter()
        .enumerate()
        .fold(
            (0, 0.0f64),
            |(i, m), (j, v)| if v.abs() > m { (j, v.abs()) } else { (i, m) },
        )
        .0 as f64
        - out.lead as f64;
    assert!((peak - d / SOUND_SPEED * FS).abs() <= 0.5, "{peak}");
    // (b) 직류 이득
    let mut sum = 0.0;
    for v in &out.h {
        sum += v;
    }
    assert!((sum - a).abs() <= 0.02 * a, "{sum} {a}");
    // (c) 같은 방향으로 거리를 2배로
    let mic2 = [
        src[0] + 2.0 * (mic[0] - src[0]),
        src[1] + 2.0 * (mic[1] - src[1]),
        src[2] + 2.0 * (mic[2] - src[2]),
    ];
    let big = room([0.3; 6], 0);
    let r1 = ignd_core::room::image_arrival(
        &big,
        &big.images(src)[0],
        mic,
        &omni,
        &RirOptions::green(FS),
    );
    let r2 = ignd_core::room::image_arrival(
        &big,
        &big.images(src)[0],
        mic2,
        &omni,
        &RirOptions::green(FS),
    );
    let d2 = dist(src, mic2);
    let want = d / d2 * exp(-AIR_ABSORPTION_NP_PER_M * (d2 - d));
    assert!((r2.1 / r1.1 - want).abs() <= 1e-12 * want);
}

/// 시험 2: 1차 6벽 반사의 지연과 진폭
#[test]
fn first_order_reflections_match_mirror_images() {
    let alpha = [0.1, 0.2, 0.3, 0.45, 0.6, 0.75];
    let r = room(alpha, 1);
    let (src, mic) = ([2.0, 3.0, 1.5], [5.0, 4.0, 1.2]);
    let [lx, ly, lz] = r.dimensions_m;
    let mirrors = [
        ([-src[0], src[1], src[2]], 0),
        ([2.0 * lx - src[0], src[1], src[2]], 1),
        ([src[0], -src[1], src[2]], 2),
        ([src[0], 2.0 * ly - src[1], src[2]], 3),
        ([src[0], src[1], -src[2]], 4),
        ([src[0], src[1], 2.0 * lz - src[2]], 5),
    ];
    let images = r.images(src);
    assert_eq!(images.len(), 7);
    let opts = RirOptions::green(FS);
    let mut arrivals = Vec::new();
    for im in &images {
        let (t, amp) = ignd_core::room::image_arrival(&r, im, mic, &omni, &opts);
        arrivals.push((t, amp));
        if im.order == 0 {
            continue;
        }
        let (pos, face) = mirrors
            .iter()
            .find(|(p, _)| dist(*p, im.position) < 1e-12)
            .unwrap_or_else(|| panic!("모르는 이미지 {:?}", im.position));
        let _ = pos;
        let dk = dist(im.position, mic);
        let want = sqrt(1.0 - alpha[*face]) * exp(-AIR_ABSORPTION_NP_PER_M * dk) / (4.0 * PI * dk);
        assert!((t - dk / SOUND_SPEED).abs() <= 1e-12, "{t}");
        assert!((amp - want).abs() <= 1e-12 * want, "{face}: {amp} {want}");
    }
    let out = rir(&r, src, mic, &omni, &opts);
    let want = expected(&arrivals, out.lead, out.h.len());
    let top = max_abs(&want);
    for (x, y) in out.h.iter().zip(&want) {
        assert!((x - y).abs() <= 1e-12 * top);
    }
}

/// 시험 3: anechoic는 직접음만 남는다(차수 0 RIR과 모든 탭이 정확히 같다).
#[test]
fn anechoic_has_no_reflections() {
    let spec = |order| RoomSpec {
        preset: Some(RoomPreset::Anechoic),
        dimensions_m: None,
        surfaces: None,
        max_order: Some(order),
        air_absorption_np_per_m: None,
    };
    let (src, mic) = ([2.0, 3.0, 1.5], [4.0, 2.5, 1.2]);
    let opts = RirOptions::green(FS);
    let r0 = rir(&spec(0).resolve(true).unwrap(), src, mic, &omni, &opts);
    let r8 = rir(&spec(8).resolve(true).unwrap(), src, mic, &omni, &opts);
    assert_eq!(r0, r8);
    let arrival = (dist(src, mic) / SOUND_SPEED * FS) as usize + r0.lead;
    let mut tail = 0.0;
    for (i, v) in r8.h.iter().enumerate() {
        if i > arrival + SINC_HALF + 1 {
            tail += v * v;
        }
    }
    assert_eq!(tail, 0.0);
}

/// 프리셋 기본값과 기준 배치(음원 (0.3, 0.4, 0.35)·치수, 마이크 (0.6, 0.55, 0.45)·치수)의 감쇠
fn preset_decays() -> Vec<(RoomPreset, ignd_core::room::Decay)> {
    let mut rows = Vec::new();
    for preset in [
        RoomPreset::Cathedral,
        RoomPreset::PracticeRoom,
        RoomPreset::RecordingStudio,
        RoomPreset::Anechoic,
    ] {
        let r = RoomSpec {
            preset: Some(preset),
            dimensions_m: None,
            surfaces: None,
            max_order: None,
            air_absorption_np_per_m: None,
        }
        .resolve(true)
        .unwrap();
        let [x, y, z] = r.dimensions_m;
        let src = [0.3 * x, 0.4 * y, 0.35 * z];
        let mic = [0.6 * x, 0.55 * y, 0.45 * z];
        let out = rir(&r, src, mic, &omni, &RirOptions::green(FS));
        let d = decay(&out.h, FS);
        eprintln!(
            "G4 {}: EDT {:?} s, RT60(T20) {:?} s, Sabine {:.3} s, Eyring {:.3} s, 이미지 {}, RIR {:.3} s",
            preset.name(),
            d.edt_s,
            d.rt60_s,
            r.sabine_rt60_s(),
            r.eyring_rt60_s(),
            r.images(src).len(),
            out.h.len() as f64 / FS
        );
        rows.push((preset, d));
    }
    rows
}

/// 등록 뒤 추가(판정 아님, 회귀 방지): 반사가 있는 세 프리셋은 EDT·RT60이 단조로 줄고, anechoic은
/// 창 sinc 하나라 EDC가 1–2표본 만에 −10 dB 아래로 떨어져 EDT·RT60을 정의할 수 없다(None).
#[test]
fn reverberant_presets_are_ordered_and_anechoic_decay_is_undefined() {
    let rows = preset_decays();
    for w in rows[..3].windows(2) {
        let (a, b) = (w[0].1, w[1].1);
        assert!(
            a.edt_s.unwrap() > b.edt_s.unwrap() && a.rt60_s.unwrap() > b.rt60_s.unwrap(),
            "{rows:?}"
        );
    }
    assert_eq!(rows[3].1.edt_s, None);
    assert_eq!(rows[3].1.rt60_s, None);
}

/// 시험 4(등록 기준 그대로): 프리셋의 EDT·RT60이 cathedral > practice_room > recording_studio > anechoic로
/// 줄어든다. **불합격**: anechoic의 EDT·RT60이 정의되지 않는다(None). experiments/log.md "G4-1 결과" 참조.
#[test]
#[ignore = "등록 기준 ④ 불합격(anechoic EDT/RT60 None), 기록용"]
fn presets_are_ordered_by_reverberation() {
    let mut rows = Vec::new();
    for preset in [
        RoomPreset::Cathedral,
        RoomPreset::PracticeRoom,
        RoomPreset::RecordingStudio,
        RoomPreset::Anechoic,
    ] {
        let r = RoomSpec {
            preset: Some(preset),
            dimensions_m: None,
            surfaces: None,
            max_order: None,
            air_absorption_np_per_m: None,
        }
        .resolve(true)
        .unwrap();
        let [x, y, z] = r.dimensions_m;
        let src = [0.3 * x, 0.4 * y, 0.35 * z];
        let mic = [0.6 * x, 0.55 * y, 0.45 * z];
        let out = rir(&r, src, mic, &omni, &RirOptions::green(FS));
        let d = decay(&out.h, FS);
        eprintln!(
            "G4 {}: EDT {:?} s, RT60(T20) {:?} s, Sabine {:.3} s, Eyring {:.3} s, 이미지 {}, RIR {:.3} s",
            preset.name(),
            d.edt_s,
            d.rt60_s,
            r.sabine_rt60_s(),
            r.eyring_rt60_s(),
            r.images(src).len(),
            out.h.len() as f64 / FS
        );
        rows.push((d.edt_s.unwrap(), d.rt60_s.unwrap()));
    }
    for w in rows.windows(2) {
        assert!(w[0].0 > w[1].0 && w[0].1 > w[1].1, "{rows:?}");
    }
}
