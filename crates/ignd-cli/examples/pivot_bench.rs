//! 방향 전환 P2③: 안쪽만 3차원 공기(`AirVolume{inside, !outside}`)의 렌더 시간·에너지·지표.
//! 등록 기준은 experiments/log.md "방향 전환(pivot)".
//! 실행: cargo run --release -p ignd-cli --example pivot_bench
use ignd_core::air::AirVolume;
use ignd_core::analysis::diagnose;
use ignd_core::performance::perform;
use ignd_core::resample::decimate_by_two;
use ignd_core::snare::Params;
use ignd_core::snare_spec::{HeadDamping, SnareSpec};
use std::time::Instant;

const BASE: &str = r#"{
  "schema_version": "0.2-g1", "mode": "realistic",
  "instrument": { "id": "s", "type": "membrane.snare", "diameter_m": 0.3556, "depth_m": 0.1397,
    "batter": { "tension_n_per_m": 3000.0, "area_density_kg_m2": 0.353 },
    "resonant": { "tension_n_per_m": 3000.0, "area_density_kg_m2": 0.106 },
    "strainer": { "engaged": true, "wire_count": 20, "wire_tension_n": 5.0,
                  "wire_density_kg_m": 0.003, "wire_length_m": 0.33, "preload_m": 0.0 } },
  "performance": [ { "time_s": 0.0, "type": "strike", "position_normalized": [0.0, 0.3], "speed_m_s": 5.0 } ],
  "render": { "sample_rate_hz": 48000, "duration_s": 0.6, "quality": "draft" } }"#;

fn spec(quality: &str, rho: f64, speed: f64) -> SnareSpec {
    let mut v: serde_json::Value = serde_json::from_str(BASE).unwrap();
    v["render"]["quality"] = quality.into();
    v["performance"][0]["position_normalized"] = serde_json::json!([0.0, rho]);
    v["performance"][0]["speed_m_s"] = speed.into();
    SnareSpec::from_json(&v.to_string(), false).unwrap()
}

fn interior(p: &mut Params) {
    p.air_volume = Some(AirVolume {
        inside: true,
        outside: false,
        margin_m: 0.12,
        absorbing: true,
        layers: Some(8),
        graded: false,
        wall_mass: true,
    });
    p.air_viscosity_m = 2.0e-6;
}

#[derive(Clone, Copy, PartialEq)]
enum Cond {
    Legacy,
    Literature,
    Interior,
}

fn params(s: &SnareSpec, c: Cond) -> Params {
    let mut p = s.params();
    if c != Cond::Legacy {
        p.head_loss = HeadDamping::Literature.head_loss();
    }
    if c == Cond::Interior {
        interior(&mut p);
    }
    p
}

fn render(s: &SnareSpec, c: Cond) -> (f64, Vec<f64>, usize, bool) {
    let p = params(s, c);
    let t0 = Instant::now();
    let o = perform(&p, &s.score()).unwrap();
    let dt = t0.elapsed().as_secs_f64();
    let x = if p.fs > 50_000.0 {
        decimate_by_two(&o.pressure)
    } else {
        o.pressure.clone()
    };
    let bad = o.diverged || x.iter().any(|v| !v.is_finite());
    (dt, x, o.wire_contacts, bad)
}

fn main() {
    let names = [
        (Cond::Legacy, "legacy 균일"),
        (Cond::Literature, "literature 균일"),
        (Cond::Interior, "literature 3d_interior"),
    ];
    println!("## 렌더 시간 (0.6 s 한 타, r/R 0.3, 5 m/s, 3회 중앙값)");
    for q in ["draft", "production"] {
        for (c, name) in names {
            let s = spec(q, 0.3, 5.0);
            let mut t: Vec<f64> = (0..3).map(|_| render(&s, c).0).collect();
            t.sort_by(f64::total_cmp);
            println!("{q:10} {name:24} {:.3} s", t[1]);
        }
    }
    println!("\n## 에너지 (3d_interior, draft, record_energy)");
    for damping in [false, true] {
        let s = spec("draft", 0.3, 5.0);
        let mut p = params(&s, Cond::Interior);
        p.record_energy = true;
        p.damping = damping;
        p.seconds = 0.1;
        let o = perform(&p, &s.score()).unwrap();
        println!(
            "damping {damping}: drift {:.3e}, max step increase {:.3e}",
            o.energy_drift, o.max_step_increase
        );
    }
    println!("\n## 발산 검사와 지표 (draft)");
    for (rho, label) in [(0.0, "중앙"), (0.8, "가장자리")] {
        for speed in [1.0, 5.0, 10.0] {
            let s = spec("draft", rho, speed);
            for (c, name) in names {
                let (_, x, contacts, bad) = render(&s, c);
                let d = diagnose(&x, 48_000).unwrap();
                let f = |v: Option<f64>| v.map_or("null".to_string(), |v| format!("{v:.2}"));
                println!(
                    "{label} {speed:4} m/s {name:24} 발산 {bad} 접촉 {contacts:6} f01 {} 센트로이드 {} crest {} 2-10k {} lf_drop {} hf_drop {} rough {} rise {}",
                    f(Some(d.f01_hz)),
                    f(Some(d.spectral_centroid_hz)),
                    f(d.crest_factor),
                    f(d.band_2k_10k_db),
                    f(d.lf_drop_db),
                    f(d.hf_drop_db),
                    f(d.envelope_roughness),
                    f(Some(d.attack_rise_ms)),
                );
            }
        }
    }
}
