//! G1 공기(3차원) 실험(experiments/log.md "공기(3차원)"). 결과: target/out/air/*.f64 (little endian)
//! 실행: cargo run --release -p ignd-cli --example g1_air, 이어서 experiments/tools/air_report.py
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

const SPEEDS: [f64; 3] = [1.0, 5.0, 10.0];
const RHOS: [f64; 5] = [0.0, 0.15, 0.3, 0.45, 0.6];

fn dump(name: &str, v: &[f64]) {
    let mut f = std::fs::File::create(format!("target/out/air/{name}.f64")).expect("file");
    for x in v {
        f.write_all(&x.to_le_bytes()).expect("write");
    }
}

fn main() {
    std::fs::create_dir_all("target/out/air").expect("dir");
    let with = |inside, outside, margin_m| Params {
        fs: 96_000.0,
        seconds: 0.12,
        air_volume: Some(AirVolume {
            inside,
            outside,
            margin_m,
            absorbing: true,
            layers: None,
            graded: false,
            wall_mass: false,
        }),
        ..Params::default()
    };
    if std::env::args().nth(1).as_deref() == Some("listen") {
        // 청취용 0.5 s(5 m/s, r/R 0.3). 이어 붙이기는 experiments/log.md 참고
        std::thread::scope(|s| {
            for (name, inside, outside, strainer_on) in [
                ("A0_off", false, false, false),
                ("A3_off", true, true, false),
                ("A0_on", false, false, true),
                ("A2_on", false, true, true),
                ("A3_on", true, true, true),
            ] {
                s.spawn(move || {
                    let o = simulate(&Params {
                        seconds: 0.5,
                        strainer_on,
                        ..with(inside, outside, 0.12)
                    })
                    .expect("simulate");
                    dump(&format!("listen_{name}"), &o.pressure);
                });
            }
        });
        return;
    }
    let mut jobs = Vec::new();
    for (name, p) in [
        ("A0", with(false, false, 0.12)),
        ("A1", with(true, false, 0.12)),
        ("A2", with(false, true, 0.12)),
        ("A3", with(true, true, 0.12)),
    ] {
        for strainer_on in [true, false] {
            for speed_m_s in SPEEDS {
                for strike_rho in RHOS {
                    jobs.push((
                        format!(
                            "{name}_{}_{speed_m_s}_{strike_rho}",
                            if strainer_on { "on" } else { "off" }
                        ),
                        Params {
                            strainer_on,
                            speed_m_s,
                            strike_rho,
                            ..p
                        },
                    ));
                }
            }
        }
    }
    for on in [true, false] {
        jobs.push((
            format!("A3wide_{}_5_0.3", if on { "on" } else { "off" }),
            Params {
                strainer_on: on,
                ..with(true, true, 0.20)
            },
        ));
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some((name, p)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let t = std::time::Instant::now();
                    match simulate(p) {
                        Ok(o) if !o.diverged => {
                            dump(&format!("{name}_sum"), &o.pressure);
                            dump(&format!("{name}_wire"), &o.wire_force);
                            if name.ends_with("_5_0.3") {
                                println!(
                                    "{name}: {:.1} s, 막 노드 {}+{}",
                                    t.elapsed().as_secs_f64(),
                                    o.batter_nodes,
                                    o.resonant_nodes
                                );
                            }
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
