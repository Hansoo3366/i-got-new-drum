//! G1 8단계: 세기에 따른 변화(experiments/log.md "8단계"). 결과: target/out/stage8/*_{dry,m0,m1}.f64 (96 kHz, 0.2 s)
//! 실행: cargo run --release -p ignd-cli --example g1_stage8 (무겁다), 이어서 experiments/tools/stage8_report.py
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate_with_mics, Head, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

const SCALE: f64 = 1.3694;

fn dump(name: &str, v: &[f64]) {
    let mut b = Vec::with_capacity(v.len() * 8);
    for x in v {
        b.extend_from_slice(&x.to_le_bytes());
    }
    std::fs::File::create(format!("target/out/stage8/{name}.f64"))
        .and_then(|mut f| f.write_all(&b))
        .expect("write");
}

fn main() {
    std::fs::create_dir_all("target/out/stage8").expect("dir");
    let d = Params::default();
    let head = |h: Head| Head {
        tension_n_per_m: h.tension_n_per_m * SCALE,
        ..h
    };
    let mics = [
        [0.7 * d.radius_m, 0.0, 0.05],
        [0.7 * d.radius_m, 0.0, -d.depth_m - 0.05],
    ];
    let mut jobs = Vec::new();
    // 이름, 장력 변조 η [N/m], 처짐 [µm]
    for (name, eta, sag) in [
        ("00", 0.0, 0.0),
        ("E0", 4.9e5, 0.0),
        ("0S", 0.0, 80.0),
        ("ES", 4.9e5, 80.0),
        ("Em", 2.45e5, 0.0),
        ("Ep", 9.8e5, 0.0),
        ("Sm", 0.0, 40.0),
        ("Sp", 0.0, 160.0),
    ] {
        for speed_m_s in [1.0, 5.0, 10.0] {
            for strike_rho in [0.15, 0.3, 0.6] {
                jobs.push((
                    format!("{name}_{speed_m_s}_{strike_rho}"),
                    Params {
                        fs: 96_000.0,
                        seconds: 0.2,
                        speed_m_s,
                        strike_rho,
                        batter: head(d.batter),
                        resonant: head(d.resonant),
                        head_loss: Some((20.0, 5.0e-4)),
                        wire_ends_on_head: true,
                        wire_tension_spread: 0.2,
                        wire_sag_m: sag * 1e-6,
                        tension_modulation: eta,
                        tension_headroom: 4.0,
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
                        ..d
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
                            println!(
                                "{name} T/T0 {:.3} 초과 {} 접촉 {}",
                                o.peak_tension_ratio, o.tension_overrun, o.wire_contacts
                            );
                        }
                        Ok(_) => println!("{name} 발산"),
                        Err(e) => println!("{name} 오류 {e}"),
                    }
                }
            });
        }
    });
}
