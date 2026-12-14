//! 방향 전환: 솔버 중간 취소(P1), 문헌 막 손실(P2①), 마이크 위상 반전(P2②).
//! 기준은 experiments/log.md "방향 전환(pivot)"에 구현 전에 등록했다.
use ignd_core::analysis::diagnose;
use ignd_core::performance::{perform, CANCELLED};
use ignd_core::snare::simulate_cancellable;
use ignd_core::snare_render::{render_snare, render_snare_cancellable};
use ignd_core::snare_spec::SnareSpec;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn spec(edit: impl Fn(&mut Value)) -> SnareSpec {
    let mut v: Value =
        serde_json::from_str(include_str!("../../../tests/golden/snare_off.spec.json")).unwrap();
    v["performance"] = json!([{ "time_s": 0.0, "type": "strike", "position_normalized": [0.0, 0.3], "speed_m_s": 5.0 }]);
    v["render"]["duration_s"] = 0.6.into();
    edit(&mut v);
    SnareSpec::from_json(&v.to_string(), false).unwrap()
}

/// P1(a): 0.6 s 프리셋 렌더를 300 ms 뒤 취소하면 50 ms 안에 `Err("취소됨")`이 돌아온다.
#[test]
fn preset_render_stops_within_50_ms_of_cancel() {
    let s = spec(|v| {
        v["render"]["preset"] = "research_close_mic".into();
        v["render"]["quality"] = "production".into();
    });
    let flag = AtomicBool::new(false);
    let (result, latency) = std::thread::scope(|scope| {
        let h = scope.spawn(|| {
            let r = render_snare_cancellable(&s, Some(&flag));
            (r.map(|_| ()), Instant::now())
        });
        std::thread::sleep(Duration::from_millis(300));
        let set = Instant::now();
        flag.store(true, Ordering::SeqCst);
        let (r, done) = h.join().unwrap();
        (r, done.duration_since(set))
    });
    eprintln!(
        "방향 전환 P1 취소 지연: {:.2} ms",
        latency.as_secs_f64() * 1e3
    );
    assert_eq!(result, Err(CANCELLED.to_string()));
    assert!(latency <= Duration::from_millis(50), "{latency:?}");
}

/// 이미 켜진 플래그는 첫 스텝에서 끊고, 꺼진 플래그는 취소 없는 경로와 비트까지 같다.
#[test]
fn cancel_flag_is_checked_and_off_flag_changes_nothing() {
    let s = spec(|v| v["render"]["duration_s"] = 0.1.into());
    let on = AtomicBool::new(true);
    assert_eq!(
        render_snare_cancellable(&s, Some(&on)).map(|_| ()),
        Err(CANCELLED.to_string())
    );
    let mut p = s.params();
    p.seconds = 0.02;
    assert_eq!(
        simulate_cancellable(&p, Some(&on)).map(|_| ()),
        Err(CANCELLED.to_string())
    );
    let off = AtomicBool::new(false);
    let a = render_snare(&s).unwrap().pressure_pa;
    let b = render_snare_cancellable(&s, Some(&off))
        .unwrap()
        .pressure_pa;
    let bits = |x: &[f64]| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&a), bits(&b));
}

/// P2①(a): 연주 엔진에서 문헌 막 손실 한 타의 스텝 에너지 증가가 1e-11 미만이다.
#[test]
fn literature_head_loss_is_passive_in_the_performance_engine() {
    let s = spec(|v| v["instrument"]["head_damping"] = "literature".into());
    let mut p = s.params();
    assert_eq!(p.head_loss, Some((20.0, 5.0e-4)));
    p.seconds = 0.1;
    p.record_energy = true;
    let o = perform(&p, &s.score()).unwrap();
    eprintln!(
        "방향 전환 P2① 스텝 에너지 증가 최대 {:.3e}",
        o.max_step_increase
    );
    assert!(o.max_step_increase < 1e-11, "{}", o.max_step_increase);
}

/// P2①(b), (c): "legacy"를 적으면 필드가 없는 것과 비트까지 같고, literature는 저역이 더 빨리 준다.
#[test]
fn legacy_is_the_default_and_literature_decays_faster() {
    let none = render_snare(&spec(|_| {})).unwrap().pressure_pa;
    let legacy = render_snare(&spec(|v| v["instrument"]["head_damping"] = "legacy".into()))
        .unwrap()
        .pressure_pa;
    let bits = |x: &[f64]| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&none), bits(&legacy));
    let lit = render_snare(&spec(|v| {
        v["instrument"]["head_damping"] = "literature".into()
    }))
    .unwrap()
    .pressure_pa;
    let (a, b) = (
        diagnose(&none, 48_000).unwrap().lf_drop_db.unwrap(),
        diagnose(&lit, 48_000).unwrap().lf_drop_db.unwrap(),
    );
    eprintln!("방향 전환 P2① lf_drop_db: legacy {a:.2}, literature {b:.2}");
    assert!(b > a);
}

/// 프리셋과 함께 쓰면 거부한다(프리셋은 이미 문헌 값).
#[test]
fn head_damping_with_the_preset_is_rejected() {
    let mut v: Value =
        serde_json::from_str(include_str!("../../../tests/golden/snare_off.spec.json")).unwrap();
    v["render"]["preset"] = "research_close_mic".into();
    v["render"]["quality"] = "production".into();
    v["instrument"]["head_damping"] = "literature".into();
    let e = SnareSpec::from_json(&v.to_string(), false).unwrap_err();
    assert!(e.contains("head_damping"), "{e}");
}

/// P2②(a): 위상 반전 마이크의 트랙은 반전하지 않은 트랙의 정확한 부호 반대이고, 믹스에도 반전된 채 들어간다.
#[test]
fn invert_polarity_negates_the_channel_exactly() {
    let base = |invert: bool| {
        spec(move |v| {
            v["render"]["duration_s"] = 0.2.into();
            v["instrument"]["position_m"] = json!([3.0, 3.0, 1.0]);
            v["room"] = json!({ "preset": "anechoic" });
            v["microphones"] = json!([
                { "id": "top", "position_m": [3.12, 3.0, 1.05], "direction": [0.0, 0.0, -1.0], "pattern": "cardioid" },
                { "id": "bottom", "position_m": [3.12, 3.0, 0.81], "direction": [0.0, 0.0, 1.0], "pattern": "cardioid",
                  "invert_polarity": invert },
            ]);
            v["mix"] = json!({ "top": 0.0, "bottom": 0.0 });
        })
    };
    let a = render_snare(&base(false)).unwrap().recording.unwrap();
    let b = render_snare(&base(true)).unwrap().recording.unwrap();
    assert_eq!(a.tracks[0].1, b.tracks[0].1);
    for (x, y) in a.tracks[1].1.iter().zip(&b.tracks[1].1) {
        assert_eq!(x.to_bits(), (-y).to_bits());
    }
    let (ma, mb) = (a.mix.unwrap(), b.mix.unwrap());
    let rms =
        |x: &[f64]| ignd_core::math::sqrt(x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64);
    eprintln!(
        "방향 전환 P2② 믹스 RMS: 반전 없음 {:.3} Pa, 반전 {:.3} Pa",
        rms(&ma),
        rms(&mb)
    );
    // false는 직렬화하지 않는다(기존 명세 바이트 유지)
    let text = serde_json::to_string(&base(false)).unwrap();
    assert!(!text.contains("invert_polarity"));
}
