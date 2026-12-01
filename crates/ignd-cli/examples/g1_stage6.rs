//! G1 6단계: 공기장의 가상 마이크(experiments/log.md "6단계"). 결과: target/out/stage6/*.f64 (96 kHz, 이름 뒤 _dry, _m0..m7)
//! 실행: cargo run --release -p ignd-cli --example g1_stage6 (무겁다), 이어서 experiments/tools/stage6_report.py
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate_with_mics, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

fn dump(name: &str, v: &[f64]) {
    let mut b = Vec::with_capacity(v.len() * 8);
    for x in v {
        b.extend_from_slice(&x.to_le_bytes());
    }
    std::fs::File::create(format!("target/out/stage6/{name}.f64"))
        .and_then(|mut f| f.write_all(&b))
        .expect("write");
}

fn main() {
    std::fs::create_dir_all("target/out/stage6").expect("dir");
    let base = Params::default();
    let (r, d) = (base.radius_m, base.depth_m);
    // m0, m1이 등록한 윗·아랫마이크, 나머지는 이웃 확인용
    let mics = [
        [0.7 * r, 0.0, 0.05],
        [0.7 * r, 0.0, -d - 0.05],
        [0.7 * r, 0.0, 0.03],
        [0.7 * r, 0.0, 0.07],
        [0.4 * r, 0.0, 0.05],
        [0.7 * r, 0.0, -d - 0.03],
        [0.7 * r, 0.0, -d - 0.07],
        [0.4 * r, 0.0, -d - 0.05],
    ];
    let mut jobs = Vec::new();
    for (name, material) in [("P1", true), ("P0", false)] {
        for speed_m_s in [1.0, 5.0, 10.0] {
            for strike_rho in [0.0, 0.15, 0.3, 0.45, 0.6] {
                jobs.push((
                    format!("{name}_{speed_m_s}_{strike_rho}"),
                    Params {
                        fs: 96_000.0,
                        seconds: 0.42,
                        speed_m_s,
                        strike_rho,
                        head_loss: material.then_some((20.0, 5.0e-4)),
                        wire_ends_on_head: material,
                        wire_tension_spread: if material { 0.2 } else { 0.0 },
                        air_viscosity_m: 2.0e-6,
                        air_volume: Some(AirVolume {
                            inside: true,
                            outside: true,
                            margin_m: 0.12,
                            absorbing: true,
                            layers: None,
                            graded: false,
                            wall_mass: false,
                        }),
                        ..base
                    },
                ));
            }
        }
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some((name, p)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match simulate_with_mics(p, &mics) {
                        Ok(o) if !o.diverged => {
                            dump(&format!("{name}_dry"), &o.pressure);
                            for (i, m) in o.mics.iter().enumerate() {
                                dump(&format!("{name}_m{i}"), m);
                            }
                            println!("{name}");
                        }
                        Ok(_) => println!("{name}: 발산"),
                        Err(e) => println!("{name}: {e}"),
                    }
                }
            });
        }
    });
}
