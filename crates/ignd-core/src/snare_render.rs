//! 스네어 명세 → Dry 음압(48 kHz).
use crate::guard::click_guard;
use crate::performance::{perform, LEVER_TIME_S};
use crate::resample::decimate_by_two;
use crate::snare::simulate_with_mics;
use crate::snare_spec::{Quality, SnareSpec};
use serde::Serialize;

/// 앞선 타격이 있는 전환의 클릭 검사
#[derive(Debug, Clone, Serialize)]
pub struct SwitchGuard {
    pub time_s: f64,
    pub passed: bool,
    pub jump_ratio: f64,
    pub dc_ratio: f64,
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
}

/// 연구용 프리셋의 96 kHz 믹스(윗마이크 − 아랫마이크)와 통계. 타격 시각만큼 앞을 0으로 채운다.
pub fn preset_mix(spec: &SnareSpec) -> Result<(Vec<f64>, SnareStats), String> {
    let (Some(preset), Some((p, time_s))) = (spec.render.preset, spec.preset_params()) else {
        return Err("프리셋이 없는 명세입니다".into());
    };
    let o = simulate_with_mics(&p, &preset.mics(p.radius_m, p.depth_m))?;
    if o.diverged || o.mics.iter().flatten().any(|v| !v.is_finite()) {
        return Err("수치 발산: 이 설정은 계산할 수 없습니다".into());
    }
    let mut mix = vec![0.0; (time_s * p.fs).round() as usize];
    mix.extend(o.mics[0].iter().zip(&o.mics[1]).map(|(a, b)| a - b));
    mix.resize((spec.render.duration_s * p.fs).round() as usize, 0.0);
    let stats = SnareStats {
        peak_pressure_pa: 0.0,
        batter_nodes: o.batter_nodes,
        resonant_nodes: o.resonant_nodes,
        wire_contact_points: o.contact_points,
        wire_contacts: o.wire_contacts,
        peak_wire_force_n: o.peak_wire_force,
        lever_work_j: 0.0,
        switch_guard: Vec::new(),
    };
    Ok((mix, stats))
}

fn render_preset(spec: &SnareSpec) -> Result<SnareRendered, String> {
    let (mix, mut stats) = preset_mix(spec)?;
    let pressure_pa = decimate_by_two(&mix);
    stats.peak_pressure_pa = pressure_pa.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    Ok(SnareRendered { pressure_pa, stats })
}

pub fn render_snare(spec: &SnareSpec) -> Result<SnareRendered, String> {
    if spec.render.preset.is_some() {
        return render_preset(spec);
    }
    let o = perform(&spec.params(), &spec.score())?;
    if o.diverged || o.pressure.iter().any(|v| !v.is_finite()) {
        return Err("수치 발산: 이 설정은 계산할 수 없습니다".into());
    }
    let pressure = match spec.render.quality {
        Quality::Draft => o.pressure,
        Quality::Production => decimate_by_two(&o.pressure),
    };
    let score = spec.score();
    let mut switch_guard = Vec::new();
    for s in &score.switches {
        let strike = score
            .strikes
            .iter()
            .map(|h| h.time_s)
            .filter(|t| *t <= s.time_s)
            .reduce(f64::max);
        if let Some(strike) = strike {
            let v = click_guard(&pressure, 48_000.0, strike, s.time_s, LEVER_TIME_S);
            switch_guard.push(SwitchGuard {
                time_s: s.time_s,
                passed: v.passed,
                jump_ratio: v.jump_ratio,
                dc_ratio: v.dc_ratio,
            });
        }
    }
    let peak = pressure.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    Ok(SnareRendered {
        stats: SnareStats {
            peak_pressure_pa: peak,
            batter_nodes: o.batter_nodes,
            resonant_nodes: o.resonant_nodes,
            wire_contact_points: o.contact_points,
            wire_contacts: o.wire_contacts,
            peak_wire_force_n: o.peak_wire_force,
            lever_work_j: o.lever_work_j,
            switch_guard,
        },
        pressure_pa: pressure,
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

    /// 프리셋의 신호는 한 타 솔버의 (윗마이크 − 아랫마이크)이고 타격 시각만큼 정확히 늦다.
    #[test]
    fn preset_is_the_single_hit_mix_delayed_to_the_strike() {
        let now = preset(|_| {}).unwrap();
        let late = preset(|v| {
            v["performance"][0]["time_s"] = 0.01.into();
        })
        .unwrap();
        let (p, t) = now.preset_params().unwrap();
        assert_eq!(t, 0.0);
        assert_eq!(p.head_loss, Some((20.0, 5.0e-4)));
        let mics = now.render.preset.unwrap().mics(p.radius_m, p.depth_m);
        let o = simulate_with_mics(&p, &mics).unwrap();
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
        let (p, _) = s.preset_params().unwrap();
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
        let s = preset(|v| v["performance"][0]["speed_m_s"] = 7.0.into()).unwrap();
        let (p, _) = s.preset_params().unwrap();
        assert_eq!((p.speed_m_s, p.strike_rho, p.fs), (7.0, 0.3, 96_000.0));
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

    #[test]
    fn preset_rejects_what_the_single_hit_solver_cannot_do() {
        assert!(preset(|_| {}).is_ok());
        let strike = || {
            serde_json::json!({ "time_s": 0.02, "type": "strike",
                "position_normalized": [0.0, 0.3], "speed_m_s": 5.0 })
        };
        type Edit = fn(&mut serde_json::Value);
        let bad: [(&str, Edit); 6] = [
            ("off axis", |v| {
                v["performance"][0]["position_normalized"] = serde_json::json!([0.1, 0.3])
            }),
            ("negative", |v| {
                v["performance"][0]["position_normalized"] = serde_json::json!([0.0, -0.3])
            }),
            ("draft", |v| v["render"]["quality"] = "draft".into()),
            ("preload", |v| {
                v["instrument"]["strainer"]["preload_m"] = 1.0e-4.into()
            }),
            ("off", |v| {
                v["instrument"]["strainer"]["engaged"] = false.into()
            }),
            ("unknown", |v| v["render"]["preset"] = "loud".into()),
        ];
        for (name, f) in bad {
            assert!(preset(f).is_err(), "{name}");
        }
        assert!(preset(|v| v["performance"].as_array_mut().unwrap().push(strike())).is_err());
        let switch =
            serde_json::json!({ "time_s": 0.02, "type": "set_strainer", "engaged": false });
        assert!(preset(|v| v["performance"]
            .as_array_mut()
            .unwrap()
            .push(switch.clone()))
        .is_err());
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
}
