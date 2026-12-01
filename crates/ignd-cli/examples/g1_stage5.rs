//! G1 5단계: 안쪽 3차원 공기와 점성 손실(experiments/log.md "5단계"). 결과: target/out/stage5/*.f64 (96 kHz)
//! 실행: cargo run --release -p ignd-cli --example g1_stage5 (무겁다), 이어서 experiments/tools/stage5_report.py
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

fn main() {
    std::fs::create_dir_all("target/out/stage5").expect("dir");
    let only = std::env::args().nth(1);
    let mut jobs = Vec::new();
    // 이름, 안쪽 3차원, 점성, 4단계 L1W0E1D1의 재질
    for (name, inside, viscous, material) in [
        ("N1", true, true, true),
        ("N0", false, true, true),
        ("N2", true, false, true),
        ("N3", true, true, false),
    ] {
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
                        air_viscosity_m: if viscous { 2.0e-6 } else { 0.0 },
                        air_volume: Some(AirVolume {
                            inside,
                            outside: true,
                            margin_m: 0.12,
                            absorbing: true,
                            layers: None,
                            graded: false,
                            wall_mass: false,
                        }),
                        ..Params::default()
                    },
                ));
            }
        }
    }
    if let Some(o) = only {
        jobs.retain(|(n, _)| *n == o);
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some((name, p)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match simulate(p) {
                        Ok(o) if !o.diverged => {
                            let mut b = Vec::with_capacity(o.pressure.len() * 8);
                            for x in &o.pressure {
                                b.extend_from_slice(&x.to_le_bytes());
                            }
                            std::fs::File::create(format!("target/out/stage5/{name}.f64"))
                                .and_then(|mut f| f.write_all(&b))
                                .expect("write");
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
