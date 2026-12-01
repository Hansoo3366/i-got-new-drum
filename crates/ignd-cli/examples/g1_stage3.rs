//! G1 3단계: 와이어 끝을 막에 붙이기(experiments/log.md "3단계"). 결과: target/out/stage3/*.f64 (little endian, 96 kHz)
//! 실행: cargo run --release -p ignd-cli --example g1_stage3, 이어서 experiments/tools/stage3_report.py
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate, Params, Wire};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

fn main() {
    std::fs::create_dir_all("target/out/stage3").expect("dir");
    let air = AirVolume {
        inside: false,
        outside: true,
        margin_m: 0.12,
        absorbing: true,
        layers: Some(8),
        graded: false,
        wall_mass: true,
    };
    let mut jobs = Vec::new();
    // E = 끝 부착, F = 끝 고정(F5는 base와 같은 설정)
    for (name, attached, tension_n) in [
        ("E25", true, 2.5),
        ("E5", true, 5.0),
        ("E10", true, 10.0),
        ("F25", false, 2.5),
        ("F5", false, 5.0),
        ("F10", false, 10.0),
    ] {
        for speed_m_s in [1.0, 5.0, 10.0] {
            for strike_rho in [0.0, 0.15, 0.3, 0.45, 0.6] {
                let base = Params::default();
                jobs.push((
                    format!("{name}_{speed_m_s}_{strike_rho}"),
                    Params {
                        fs: 96_000.0,
                        seconds: 0.42,
                        speed_m_s,
                        strike_rho,
                        wire_ends_on_head: attached,
                        wire: Wire {
                            tension_n,
                            ..base.wire
                        },
                        air_volume: Some(air),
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
                    match simulate(p) {
                        Ok(o) if !o.diverged => {
                            let mut b = Vec::with_capacity(o.pressure.len() * 8);
                            for x in &o.pressure {
                                b.extend_from_slice(&x.to_le_bytes());
                            }
                            std::fs::File::create(format!("target/out/stage3/{name}.f64"))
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
