//! 스네어 명세 → Dry 음압(48 kHz).
use crate::guard::click_guard;
use crate::performance::{perform_cancellable, CANCELLED, LEVER_TIME_S};
use crate::resample::decimate_by_two;
use crate::snare_spec::{Quality, SnareSpec};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};

/// 앞선 타격이 있는 전환의 클릭 검사. 잴 수 없는 비는 None이고 manifest에 null로 적힌다
/// (유한한 값은 f64와 같은 숫자로 적힌다).
#[derive(Debug, Clone, Serialize)]
pub struct SwitchGuard {
    pub time_s: f64,
    pub passed: bool,
    pub jump_ratio: Option<f64>,
    pub dc_ratio: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnareStats {
    pub peak_pressure_pa: f64,
    pub batter_nodes: usize,
    pub resonant_nodes: usize,
    pub wire_contact_points: usize,
    pub wire_contacts: usize,
    pub peak_wire_force_n: f64,
    /// 스트레이너 레버가 와이어에 한 일
    pub lever_work_j: f64,
    pub switch_guard: Vec<SwitchGuard>,
}

#[derive(Debug, Clone)]
pub struct SnareRendered {
    pub pressure_pa: Vec<f64>,
    pub stats: SnareStats,
    /// 방·마이크(G4-2)가 있을 때의 트랙
    pub recording: Option<Recording>,
}

/// 가상 마이크 트랙(48 kHz, Dry와 같은 길이)
#[derive(Debug, Clone)]
pub struct Recording {
    pub room: crate::room::Room,
    pub batter_center_m: [f64; 3],
    pub resonant_center_m: [f64; 3],
    /// (마이크 id, 음압 [Pa]), 명세 순서
    pub tracks: Vec<(String, Vec<f64>)>,
    pub diagnostics: Vec<crate::mic::MicDiagnostics>,
    pub mix: Option<Vec<f64>>,
}

/// 연구용 프리셋의 96 kHz 믹스(윗마이크 − 아랫마이크)와 통계. 연타와 전환은 연주 엔진이 푼다.
pub fn preset_mix(spec: &SnareSpec) -> Result<(Vec<f64>, SnareStats), String> {
    preset_mix_cancellable(spec, None)
}

fn preset_mix_cancellable(
    spec: &SnareSpec,
    cancel: Option<&AtomicBool>,
) -> Result<(Vec<f64>, SnareStats), String> {
    let (Some(preset), Some(p)) = (spec.render.preset, spec.preset_params()) else {
        return Err("프리셋이 없는 명세입니다".into());
    };
    let mics = preset.mics(p.radius_m, p.depth_m);
    let o = perform_cancellable(&p, &spec.score(), &mics, false, cancel)?;
    if o.diverged || o.mics.iter().flatten().any(|v| !v.is_finite()) {
        return Err("수치 발산: 이 설정은 계산할 수 없습니다".into());
    }
    let mix = o.mics[0]
        .iter()
        .zip(&o.mics[1])
        .map(|(a, b)| a - b)
        .collect();
    let stats = SnareStats {
        peak_pressure_pa: 0.0,
        batter_nodes: o.batter_nodes,
        resonant_nodes: o.resonant_nodes,
        wire_contact_points: o.contact_points,
        wire_contacts: o.wire_contacts,
        peak_wire_force_n: o.peak_wire_force,
        lever_work_j: o.lever_work_j,
        switch_guard: Vec::new(),
    };
    Ok((mix, stats))
}

pub fn render_snare(spec: &SnareSpec) -> Result<SnareRendered, String> {
    render_snare_cancellable(spec, None)
}

/// `render_snare`에 중간 취소를 더한 것. `cancel`이 켜지면 `Err(CANCELLED)`. None이면 비트까지 같다.
pub fn render_snare_cancellable(
    spec: &SnareSpec,
    cancel: Option<&AtomicBool>,
) -> Result<SnareRendered, String> {
    let mut recording = None;
    let (pressure, mut stats) = if spec.render.preset.is_some() {
        let (mix, stats) = preset_mix_cancellable(spec, cancel)?;
        (decimate_by_two(&mix), stats)
    } else {
        let o = perform_cancellable(&spec.params(), &spec.score(), &[], true, cancel)?;
        if o.diverged || o.pressure.iter().any(|v| !v.is_finite()) {
            return Err("수치 발산: 이 설정은 계산할 수 없습니다".into());
        }
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err(CANCELLED.into());
        }
        if spec.room.is_some() {
            recording = Some(record(spec, &o)?);
        }
        let pressure = match spec.render.quality {
            Quality::Draft => o.pressure,
            Quality::Production => decimate_by_two(&o.pressure),
        };
        let stats = SnareStats {
            peak_pressure_pa: 0.0,
            batter_nodes: o.batter_nodes,
            resonant_nodes: o.resonant_nodes,
            wire_contact_points: o.contact_points,
            wire_contacts: o.wire_contacts,
            peak_wire_force_n: o.peak_wire_force,
            lever_work_j: o.lever_work_j,
            switch_guard: Vec::new(),
        };
        (pressure, stats)
    };
    let score = spec.score();
    for s in &score.switches {
        let strike = score
            .strikes
            .iter()
            .map(|h| h.time_s)
            .filter(|t| *t <= s.time_s)
            .reduce(f64::max);
        if let Some(strike) = strike {
            let v = click_guard(&pressure, 48_000.0, strike, s.time_s, LEVER_TIME_S);
            stats.switch_guard.push(SwitchGuard {
                time_s: s.time_s,
                passed: v.passed,
                jump_ratio: v.jump_ratio,
                dc_ratio: v.dc_ratio,
            });
        }
    }
    stats.peak_pressure_pa = pressure.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    Ok(SnareRendered {
        stats,
        pressure_pa: pressure,
        recording,
    })
}

/// 두 막을 점 음원으로 놓고 마이크마다 방의 RIR로 트랙을 만든다(G4-2).
fn record(spec: &SnareSpec, o: &crate::snare::Output) -> Result<Recording, String> {
    use crate::mic::{diagnostics, mix, record as record_mic, Source};
    use crate::radiation::DRY_DISTANCE_M;
    let setup = spec.recording_setup()?.ok_or("room이 없는 명세입니다")?;
    let at48 = |x: &[f64]| match spec.render.quality {
        Quality::Draft => x.to_vec(),
        Quality::Production => decimate_by_two(x),
    };
    // Dry의 막별 기여는 이미 "바깥면이 바깥으로 움직이면 양의 음압"이다(윗막은 위, 아랫막은 아래). 그대로 쓴다.
    let resonant = at48(&o.resonant_pressure);
    let sources = [
        Source {
            position: setup.batter_center_m,
            signal: at48(&o.batter_pressure),
            ref_distance_m: DRY_DISTANCE_M,
        },
        Source {
            position: setup.resonant_center_m,
            signal: resonant,
            ref_distance_m: DRY_DISTANCE_M + spec.instrument.depth_m,
        },
    ];
    let fs = 48_000.0;
    let len = sources[0].signal.len();
    let mics = spec.microphones.as_deref().unwrap_or(&[]);
    let mut tracks = Vec::new();
    let mut diag = Vec::new();
    for m in mics {
        let t = record_mic(&setup.room, &sources, m, fs, len)?;
        if t.iter().any(|v| !v.is_finite()) {
            return Err(format!("마이크 {} 트랙에 NaN/Inf가 있습니다", m.id));
        }
        tracks.push((m.id.clone(), t));
        diag.push(diagnostics(&setup.room, &sources, m, fs)?);
    }
    let mixed = spec.mix.as_ref().map(|g| mix(&tracks, g));
    Ok(Recording {
        room: setup.room,
        batter_center_m: setup.batter_center_m,
        resonant_center_m: setup.resonant_center_m,
        tracks,
        diagnostics: diag,
        mix: mixed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(quality: &str) -> SnareSpec {
        let text = include_str!("../../../tests/golden/snare_off.spec.json")
            .replace("\"draft\"", &format!("\"{quality}\""))
            .replace("\"duration_s\": 0.4", "\"duration_s\": 0.1");
        SnareSpec::from_json(&text, false).unwrap()
    }

    /// production은 내부 96 kHz를 48 kHz로 내린 것이라 길이가 같고, 20 ms 뒤의 타격 시각도 같다.
    #[test]
    fn production_is_decimated_to_the_same_timeline_as_draft() {
        let draft = render_snare(&spec("draft")).unwrap().pressure_pa;
        let production = render_snare(&spec("production")).unwrap().pressure_pa;
        assert_eq!(draft.len(), 4800);
        assert_eq!(production.len(), 4800);
        let onset = |x: &[f64]| {
            let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            x.iter().position(|v| v.abs() > 0.02 * peak).unwrap() as f64
        };
        assert!((onset(&draft) - onset(&production)).abs() <= 3.0);
    }

    const PRESET: &str = include_str!("../../../examples/snare_research_close_mic.json");

    fn preset(edit: impl Fn(&mut serde_json::Value)) -> Result<SnareSpec, String> {
        let mut v: serde_json::Value = serde_json::from_str(PRESET).unwrap();
        v["render"]["duration_s"] = 0.06.into();
        edit(&mut v);
        SnareSpec::from_json(&v.to_string(), false)
    }

    /// 프리셋의 신호는 (윗마이크 − 아랫마이크)이고, 타격 하나면 한 타 솔버와 같으며, 타격 시각만큼 정확히 늦다.
    #[test]
    fn preset_is_the_single_hit_mix_delayed_to_the_strike() {
        let now = preset(|_| {}).unwrap();
        let late = preset(|v| {
            v["performance"][0]["time_s"] = 0.01.into();
        })
        .unwrap();
        let p = crate::snare::Params {
            speed_m_s: 5.0,
            strike_rho: 0.3,
            ..now.preset_params().unwrap()
        };
        let mics = now.render.preset.unwrap().mics(p.radius_m, p.depth_m);
        let o = crate::snare::simulate_with_mics(&p, &mics).unwrap();
        let want: Vec<f64> = o.mics[0]
            .iter()
            .zip(&o.mics[1])
            .map(|(a, b)| a - b)
            .collect();
        let (mix, stats) = preset_mix(&now).unwrap();
        assert_eq!(mix, want);
        assert!(stats.wire_contacts > 0);
        let (shifted, _) = preset_mix(&late).unwrap();
        assert_eq!(shifted.len(), mix.len());
        assert!(shifted[..960].iter().all(|v| *v == 0.0));
        assert_eq!(shifted[960..], mix[..mix.len() - 960]);
        let r = render_snare(&now).unwrap();
        assert_eq!(r.pressure_pa, decimate_by_two(&mix));
        let peak = r.pressure_pa.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        assert_eq!(r.stats.peak_pressure_pa, peak);
    }

    /// 프리셋은 악기의 물성을 바꾸지 않는다(장력은 명세의 값 그대로).
    #[test]
    fn preset_keeps_the_instrument() {
        let s = preset(|v| v["instrument"]["batter"]["tension_n_per_m"] = 2500.0.into()).unwrap();
        let p = s.preset_params().unwrap();
        assert_eq!(p.batter.tension_n_per_m, 2500.0);
        assert_eq!(p.resonant.tension_n_per_m, 4108.2);
        assert_eq!(
            (p.wire.count, p.wire_gap_spread_m, p.wire_tension_spread),
            (20, 0.0, 0.0)
        );
        assert!(!p.wire_ends_on_head && p.gel.is_none() && p.wire_sag_m == 0.0);
        assert_eq!(p.tension_modulation, 0.0);
    }

    /// 프리셋의 값은 등록한 것(experiments/log.md "정리 4")과 같다.
    #[test]
    fn preset_values_are_the_registered_ones() {
        let s = preset(|_| {}).unwrap();
        let p = s.preset_params().unwrap();
        assert_eq!((p.fs, p.seconds), (96_000.0, 0.06));
        assert_eq!(p.head_loss, Some((20.0, 5.0e-4)));
        assert_eq!(p.air_viscosity_m, 2.0e-6);
        assert_eq!(
            p.air_volume,
            Some(crate::air::AirVolume {
                inside: true,
                outside: true,
                margin_m: 0.12,
                absorbing: true,
                layers: Some(8),
                graded: false,
                wall_mass: true,
            })
        );
        let r = 0.5 * 0.3556;
        assert_eq!(
            s.render.preset.unwrap().mics(r, 0.1397),
            [[0.7 * r, 0.0, 0.05], [0.7 * r, 0.0, -0.1397 - 0.05]]
        );
        assert_eq!(crate::snare_spec::Preset::FULL_SCALE_PA, 1000.0);
    }

    /// 연주 엔진으로 풀므로 연타, 전환, 어느 타격점이든 받는다. 예압도 받는다(Stage 2 B).
    /// draft와 모르는 이름은 거부한다.
    #[test]
    fn preset_takes_rolls_switches_and_preload() {
        let strike = |t: f64, x: f64| {
            serde_json::json!({ "time_s": t, "type": "strike",
                "position_normalized": [x, 0.3], "speed_m_s": 5.0 })
        };
        let switch =
            serde_json::json!({ "time_s": 0.03, "type": "set_strainer", "engaged": false });
        let roll = preset(|v| {
            let e = v["performance"].as_array_mut().unwrap();
            e.push(strike(0.02, 0.2));
            e.push(switch.clone());
        })
        .unwrap();
        let r = render_snare(&roll).unwrap();
        assert_eq!(r.stats.switch_guard.len(), 1);
        assert!(r.stats.lever_work_j != 0.0);
        let off = preset(|v| {
            v["instrument"]["strainer"]["engaged"] = false.into();
            v["performance"][0]["position_normalized"] = serde_json::json!([-0.2, -0.3]);
        });
        assert!(off.is_ok());
        let pressed = preset(|v| v["instrument"]["strainer"]["preload_m"] = 1.0e-4.into()).unwrap();
        let notes = crate::snare_spec::preset_approximations(&pressed);
        assert!(notes.iter().any(|t| t.starts_with("예압:")));
        assert!(
            !crate::snare_spec::preset_approximations(&preset(|_| {}).unwrap())
                .iter()
                .any(|t| t.starts_with("예압:"))
        );
        type Edit = fn(&mut serde_json::Value);
        let bad: [(&str, Edit); 2] = [
            ("draft", |v| v["render"]["quality"] = "draft".into()),
            ("unknown", |v| v["render"]["preset"] = "loud".into()),
        ];
        for (name, f) in bad {
            assert!(preset(f).is_err(), "{name}");
        }
    }

    /// 프리셋이 없으면 명세에 흔적이 없다(기본 manifest가 그대로다). 있으면 이름이 남는다.
    #[test]
    fn preset_is_only_written_when_used() {
        let plain = spec("draft");
        assert!(plain.preset_params().is_none() && preset_mix(&plain).is_err());
        assert!(!serde_json::to_string(&plain).unwrap().contains("preset"));
        let used = serde_json::to_string(&preset(|_| {}).unwrap()).unwrap();
        assert!(used.contains("\"preset\":\"research_close_mic\""));
        let a = crate::snare_spec::preset_approximations(&preset(|_| {}).unwrap());
        assert!(a[0].contains("게이트 미통과, 연구용"));
        assert!(!a
            .iter()
            .any(|t| t.contains("Rayleigh") || t.contains("균일 압력 공동")));
        assert!(!crate::snare_spec::preset_not_implemented().contains(&"3차원 공동 음향"));
        assert!(crate::snare_spec::NOT_IMPLEMENTED.contains(&"3차원 공동 음향"));
    }

    fn unhinged_preset(edit: impl Fn(&mut serde_json::Value)) -> Result<SnareSpec, String> {
        let mut v: serde_json::Value = serde_json::from_str(PRESET).unwrap();
        v["render"]["duration_s"] = 0.06.into();
        edit(&mut v);
        SnareSpec::from_json(&v.to_string(), true)
    }

    /// 작업 1-3: 막 노드만 세던 예산이 3차원 공기 격자를 우회하지 않는다(칸 수와 칸·스텝).
    /// 등록한 프리셋(14×5.5, 0.42 s)과 최장 30 s는 그대로 받는다.
    #[test]
    fn preset_budget_counts_the_air_grid() {
        let stiff = |v: &mut serde_json::Value, d: f64| {
            v["instrument"]["diameter_m"] = d.into();
            for h in ["batter", "resonant"] {
                v["instrument"][h]["tension_n_per_m"] = 4.0e6.into();
            }
        };
        let huge = unhinged_preset(|v| stiff(v, 10.0)).unwrap_err();
        assert!(huge.contains("3차원 공기 격자가 너무 큽니다"), "{huge}");
        let long = unhinged_preset(|v| {
            stiff(v, 4.0);
            v["render"]["duration_s"] = 2.0.into();
        })
        .unwrap_err();
        assert!(long.contains("3차원 공기의 계산량"), "{long}");
        assert!(unhinged_preset(|v| stiff(v, 4.0)).is_ok());
        assert!(preset(|_| {}).is_ok());
        assert!(preset(|v| v["render"]["duration_s"] = 30.0.into()).is_ok());
        // 프리셋이 없으면 공기 예산을 보지 않는다.
        let mut plain: serde_json::Value = serde_json::from_str(PRESET).unwrap();
        plain["render"].as_object_mut().unwrap().remove("preset");
        stiff(&mut plain, 10.0);
        assert!(SnareSpec::from_json(&plain.to_string(), true).is_ok());
    }

    /// 작업 1-3: 반지름이 공기 칸보다 작으면(막 면이 비면) 검사에서 거부하고, 검사를 건너뛰어도 렌더는 패닉 대신 Err다.
    #[test]
    fn preset_rejects_a_drum_smaller_than_an_air_cell() {
        let tiny = |v: &mut serde_json::Value| {
            v["instrument"]["diameter_m"] = 0.02.into();
            v["instrument"]["strainer"]["wire_length_m"] = 0.01.into();
        };
        let e = unhinged_preset(tiny).unwrap_err();
        assert!(e.contains("공기 면이 없습니다"), "{e}");
        let mut s = preset(|_| {}).unwrap();
        s.instrument.diameter_m = 0.02;
        s.instrument.strainer.wire_length_m = 0.01;
        // 와이어 검사보다 공기 검사에 먼저 닿도록 와이어를 뺀다.
        s.instrument.strainer.engaged = false;
        s.performance.truncate(1);
        let r = std::panic::catch_unwind(|| render_snare(&s).map(|_| ()));
        let e = r.expect("패닉하면 안 됩니다").unwrap_err();
        assert!(e.contains("공기 면이 없습니다"), "{e}");
    }

    /// 작업 1-3: realistic 범위 안이어도 3차원 공기와 안정하게 결합할 수 없는 막(깊이 0.05, 면밀도 0.05)은
    /// 렌더가 아니라 명세 검사에서 거부한다. 같은 막도 기본 경로는 받는다.
    #[test]
    fn preset_runtime_air_checks_happen_at_validation() {
        let light = |v: &mut serde_json::Value| {
            v["instrument"]["depth_m"] = 0.05.into();
            for h in ["batter", "resonant"] {
                v["instrument"][h]["area_density_kg_m2"] = 0.05.into();
            }
        };
        let e = preset(light).unwrap_err();
        assert!(e.contains("막이 가벼워"), "{e}");
        let mut plain: serde_json::Value = serde_json::from_str(PRESET).unwrap();
        plain["render"].as_object_mut().unwrap().remove("preset");
        light(&mut plain);
        assert!(SnareSpec::from_json(&plain.to_string(), false).is_ok());
    }

    /// 작업 1-3: 렌더 끝(마지막 스텝)에 놓인 타격은 한 번도 실행되지 않으므로 거부한다. 마지막 스텝 안쪽은 받는다.
    #[test]
    fn strike_at_the_end_of_the_render_is_rejected() {
        let at = |t: f64, quality: &str| {
            let text = include_str!("../../../tests/golden/snare_off.spec.json")
                .replace("\"draft\"", &format!("\"{quality}\""))
                .replace("\"duration_s\": 0.4", "\"duration_s\": 0.1");
            let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
            v["performance"][0]["time_s"] = t.into();
            SnareSpec::from_json(&v.to_string(), false)
        };
        for (quality, fs) in [("draft", 48_000.0), ("production", 96_000.0)] {
            let e = at(0.1, quality).unwrap_err();
            assert!(e.contains("실행되지 않습니다"), "{e}");
            assert!(at(0.1 - 0.4 / fs, quality).is_err(), "{quality}");
            let last = at(0.1 - 1.0 / fs, quality).unwrap();
            let s = last.score();
            let start = (s.strikes[0].time_s * fs).round();
            assert!(start < (0.1 * fs).round(), "{quality}");
        }
    }

    /// G3-1: 명세의 8러그. 평균이 기준 장력과 다르거나 realistic 범위 밖이면 거부하고, 받으면 렌더에 쓰며
    /// 다시 쓴 JSON에 그대로 남는다. 러그가 없으면 직렬화에도 나오지 않는다.
    #[test]
    fn lug_tensions_in_the_spec() {
        let with = |lugs: serde_json::Value, tension: f64, unhinged: bool| {
            let text = include_str!("../../../tests/golden/snare_off.spec.json")
                .replace("\"duration_s\": 0.4", "\"duration_s\": 0.05");
            let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
            v["instrument"]["batter"]["lug_tensions_n_per_m"] = lugs;
            v["instrument"]["batter"]["tension_n_per_m"] = tension.into();
            SnareSpec::from_json(&v.to_string(), unhinged)
        };
        let lugs = [
            2800.0, 3400.0, 4200.0, 3600.0, 3000.0, 2900.0, 3100.0, 3000.0,
        ];
        let mean = crate::tension::lug_mean(&lugs);
        let ok = with(serde_json::json!(lugs), mean, false).unwrap();
        assert_eq!(ok.params().batter_lugs, Some(lugs));
        assert_eq!(ok.params().resonant_lugs, None);
        let back = serde_json::to_value(&ok).unwrap();
        assert_eq!(
            back["instrument"]["batter"]["lug_tensions_n_per_m"],
            serde_json::json!(lugs)
        );
        assert!(back["instrument"]["resonant"]
            .get("lug_tensions_n_per_m")
            .is_none());
        let r = render_snare(&ok).unwrap();
        assert!(r.pressure_pa.iter().all(|v| v.is_finite()));
        let e = with(serde_json::json!(lugs), mean + 1.0, false).unwrap_err();
        assert!(e.contains("8러그 평균"), "{e}");
        let mut low = lugs;
        low[0] = 400.0;
        let low_mean = crate::tension::lug_mean(&low);
        let e = with(serde_json::json!(low), low_mean, false).unwrap_err();
        assert!(e.contains("lug_tensions_n_per_m[0]"), "{e}");
        assert!(with(serde_json::json!(low), low_mean, true).is_ok());
        assert!(with(serde_json::json!(vec![3000.0; 7]), 3000.0, false).is_err());
        let mut bad = lugs;
        bad[3] = -1.0;
        assert!(with(serde_json::json!(bad), crate::tension::lug_mean(&bad), true).is_err());
    }
}
