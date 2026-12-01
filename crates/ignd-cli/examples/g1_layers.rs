//! G1 정리 3: S 대 Sci의 차이를 격자·안쪽 공기·벽 질량으로 나누기(experiments/log.md "정리 3"). 결과: target/out/layers/*_{m0,m1}.f64 (96 kHz)
//! 실행: cargo run --release -p ignd-cli --example g1_layers, 이어서 experiments/tools/layers_report.py
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate_with_mics, Head, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

fn main() {
    std::fs::create_dir_all("target/out/layers").expect("dir");
    let d = Params::default();
    let head = |h: Head| Head {
        tension_n_per_m: h.tension_n_per_m * 1.3694,
        ..h
    };
    let mics = [
        [0.7 * d.radius_m, 0.0, 0.05],
        [0.7 * d.radius_m, 0.0, -d.depth_m - 0.05],
    ];
    let mut jobs = Vec::new();
    // 이름, 안쪽 3차원, 층 수, 반 칸 질량. U8은 Sci, I8은 Sc와 같은 설정이다.
    for (name, inside, layers) in [
        ("U6", false, 6),
        ("U8", false, 8),
        ("U12", false, 12),
        ("U16", false, 16),
        ("U22", false, 22),
        ("I12", true, 12),
        ("I22w", true, 22),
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
                    air_volume: Some(AirVolume {
                        inside,
                        outside: true,
                        margin_m: 0.12,
                        absorbing: true,
                        layers: Some(layers),
                        graded: false,
                        wall_mass: true,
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
                            for (i, m) in o.mics.iter().enumerate() {
                                let mut b = Vec::with_capacity(m.len() * 8);
                                for x in m {
                                    b.extend_from_slice(&x.to_le_bytes());
                                }
                                std::fs::File::create(format!("target/out/layers/{name}_m{i}.f64"))
                                    .and_then(|mut f| f.write_all(&b))
                                    .expect("write");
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
