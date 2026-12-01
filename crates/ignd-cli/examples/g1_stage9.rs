//! G1 9단계: 막에 붙인 뮤트젤(experiments/log.md "9단계"). 결과: target/out/stage9/*_{dry,m0,m1}.f64 (96 kHz)
//! 실행: cargo run --release -p ignd-cli --example g1_stage9 (무겁다)
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate_with_mics, Gel, Head, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

const SCALE: f64 = 1.3694;

fn dump(name: &str, v: &[f64]) {
    let mut b = Vec::with_capacity(v.len() * 8);
    for x in v {
        b.extend_from_slice(&x.to_le_bytes());
    }
    std::fs::File::create(format!("target/out/stage9/{name}.f64"))
        .and_then(|mut f| f.write_all(&b))
        .expect("write");
}

fn main() {
    std::fs::create_dir_all("target/out/stage9").expect("dir");
    let d = Params::default();
    let head = |h: Head| Head {
        tension_n_per_m: h.tension_n_per_m * SCALE,
        ..h
    };
    let mics = [
        [0.7 * d.radius_m, 0.0, 0.05],
        [0.7 * d.radius_m, 0.0, -d.depth_m - 0.05],
    ];
    let edge = 0.82 * d.radius_m * std::f64::consts::FRAC_1_SQRT_2;
    let gel = |mass_kg, resonance_hz| {
        Some(Gel {
            center_m: [-edge, -edge],
            mass_kg,
            area_m2: 1.2e-3,
            resonance_hz,
            damping_ratio: 0.3,
        })
    };
    let mut jobs = Vec::new();
    for (name, pad) in [
        ("G0", None),
        ("G1", gel(4.0e-3, 400.0)),
        ("Gm", gel(2.0e-3, 400.0)),
        ("Gfm", gel(4.0e-3, 200.0)),
        ("Gfp", gel(4.0e-3, 800.0)),
    ] {
        for (speed_m_s, strike_rho) in [(1.0, 0.3), (10.0, 0.3), (5.0, 0.6)] {
            jobs.push((
                format!("{name}_{speed_m_s}_{strike_rho}"),
                Params {
                    fs: 96_000.0,
                    seconds: 0.42,
                    speed_m_s,
                    strike_rho,
                    batter: head(d.batter),
                    resonant: head(d.resonant),
                    head_loss: Some((20.0, 5.0e-4)),
                    air_viscosity_m: 2.0e-6,
                    gel: pad,
                    air_volume: Some(AirVolume {
                        inside: true,
                        outside: true,
                        margin_m: 0.12,
                        absorbing: true,
                        layers: None,
                        graded: false,
                        wall_mass: false,
                    }),
                    ..d
                },
            ));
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
                        Ok(_) => println!("{name} 발산"),
                        Err(e) => println!("{name} 오류 {e}"),
                    }
                }
            });
        }
    });
}
