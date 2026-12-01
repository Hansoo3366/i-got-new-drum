//! G1 4단계: 막 손실·와이어 감쇠·끝 부착·장력 편차의 요인 실험(experiments/log.md "4단계"). 결과: target/out/stage4/*.f64 (96 kHz)
//! 실행: cargo run --release -p ignd-cli --example g1_stage4, 이어서 experiments/tools/stage4_report.py
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate, Params, Wire};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

fn main() {
    std::fs::create_dir_all("target/out/stage4").expect("dir");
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
    // 이름의 네 자리는 L(막 손실) W(와이어 σ0) E(끝 부착) D(장력 편차)
    for bits in 0..16u32 {
        let on = |i: u32| bits >> (3 - i) & 1 == 1;
        for speed_m_s in [1.0, 5.0, 10.0] {
            for strike_rho in [0.0, 0.15, 0.3, 0.45, 0.6] {
                let base = Params::default();
                jobs.push((
                    format!(
                        "L{}W{}E{}D{}_{speed_m_s}_{strike_rho}",
                        on(0) as u8,
                        on(1) as u8,
                        on(2) as u8,
                        on(3) as u8
                    ),
                    Params {
                        fs: 96_000.0,
                        seconds: 0.42,
                        speed_m_s,
                        strike_rho,
                        head_loss: on(0).then_some((20.0, 5.0e-4)),
                        wire: Wire {
                            damping_per_s: if on(1) { 1.0 } else { 20.0 },
                            ..base.wire
                        },
                        wire_ends_on_head: on(2),
                        wire_tension_spread: if on(3) { 0.2 } else { 0.0 },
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
                            std::fs::File::create(format!("target/out/stage4/{name}.f64"))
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
