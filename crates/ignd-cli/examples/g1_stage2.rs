//! G1 2단계: 와이어 간격(experiments/log.md "2단계"). 결과: target/out/stage2/*.f64 (little endian, 96 kHz)
//! 실행: cargo run --release -p ignd-cli --example g1_stage2, 이어서 experiments/tools/stage2_report.py
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

fn main() {
    std::fs::create_dir_all("target/out/stage2").expect("dir");
    let air = AirVolume {
        inside: false,
        outside: true,
        margin_m: 0.12,
        absorbing: true,
        layers: Some(8),
        graded: false,
        wall_mass: true,
    };
    // 이름, 간격 편차 [µm], 처짐 [µm]
    let mut settings = vec![("base".to_string(), 0.0, 0.0)];
    for s in [10.0, 20.0, 30.0, 50.0, 70.0, 100.0] {
        settings.push((format!("s{s}"), s, 0.0));
    }
    for g in [20.0, 40.0, 80.0, 160.0, 320.0] {
        settings.push((format!("g{g}"), 0.0, g));
    }
    let mut jobs = Vec::new();
    for (name, spread_um, sag_um) in &settings {
        for speed_m_s in [1.0, 5.0, 10.0] {
            for strike_rho in [0.0, 0.15, 0.3, 0.45, 0.6] {
                jobs.push((
                    format!("{name}_{speed_m_s}_{strike_rho}"),
                    Params {
                        fs: 96_000.0,
                        seconds: 0.42,
                        speed_m_s,
                        strike_rho,
                        wire_gap_spread_m: spread_um * 1e-6,
                        wire_sag_m: sag_um * 1e-6,
                        air_volume: Some(air),
                        ..Params::default()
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
                    match simulate(p) {
                        Ok(o) if !o.diverged => {
                            let mut b = Vec::with_capacity(o.pressure.len() * 8);
                            for x in &o.pressure {
                                b.extend_from_slice(&x.to_le_bytes());
                            }
                            std::fs::File::create(format!("target/out/stage2/{name}.f64"))
                                .and_then(|mut f| f.write_all(&b))
                                .expect("write");
                        }
                        Ok(_) => println!("{name}: 발산"),
                        Err(e) => println!("{name}: {e}"),
                    }
                }
            });
        }
    });
    println!("{} 건", jobs.len());
}
