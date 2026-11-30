//! G1 되살아남(21 ms) 실험(experiments/log.md "되살아남"). 결과: target/out/revival/*.f64 (little endian)
//! 실행: cargo run --release -p ignd-cli --example g1_revival, 이어서 experiments/tools/revival_report.py
use ignd_core::snare::{simulate, Params, Wire, WireExtra};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

const SPEEDS: [f64; 3] = [1.0, 5.0, 10.0];
const RHOS: [f64; 5] = [0.0, 0.15, 0.3, 0.45, 0.6];

fn dump(name: &str, v: &[f64]) {
    let mut f = std::fs::File::create(format!("target/out/revival/{name}.f64")).expect("file");
    for x in v {
        f.write_all(&x.to_le_bytes()).expect("write");
    }
}

fn main() {
    std::fs::create_dir_all("target/out/revival").expect("dir");
    let base = Params {
        fs: 96_000.0,
        seconds: 0.12,
        ..Params::default()
    };
    let wire = |tension_n: f64, density_kg_m: f64, damping_per_s: f64| Params {
        wire: Wire {
            tension_n,
            density_kg_m,
            damping_per_s,
            ..Wire::default()
        },
        ..base
    };
    let extra = |bending_n_m2: f64, hf_damping_m2_s: f64, contact_loss_s_m: f64| Params {
        wire_extra: WireExtra {
            bending_n_m2,
            hf_damping_m2_s,
            contact_loss_s_m,
        },
        ..base
    };
    let settings = [
        (
            "base",
            Params {
                record_wires: true,
                ..base
            },
        ),
        (
            "off",
            Params {
                strainer_on: false,
                ..base
            },
        ),
        ("T2.5", wire(2.5, 3e-3, 20.0)),
        ("T10", wire(10.0, 3e-3, 20.0)),
        ("T20", wire(20.0, 3e-3, 20.0)),
        ("T6", wire(6.0, 3e-3, 20.0)),
        ("T7", wire(7.0, 3e-3, 20.0)),
        ("T8", wire(8.0, 3e-3, 20.0)),
        ("T9", wire(9.0, 3e-3, 20.0)),
        ("T12", wire(12.0, 3e-3, 20.0)),
        ("T14", wire(14.0, 3e-3, 20.0)),
        ("T16", wire(16.0, 3e-3, 20.0)),
        ("mu1.5", wire(5.0, 1.5e-3, 20.0)),
        ("mu6", wire(5.0, 6e-3, 20.0)),
        ("s60", wire(5.0, 3e-3, 60.0)),
        ("s180", wire(5.0, 3e-3, 180.0)),
        ("s540", wire(5.0, 3e-3, 540.0)),
        ("hf1e-3", extra(0.0, 1e-3, 0.0)),
        ("hf1e-2", extra(0.0, 1e-2, 0.0)),
        ("ei5e-5", extra(5e-5, 0.0, 0.0)),
        ("ei1.4e-4", extra(1.4e-4, 0.0, 0.0)),
        ("chi0.1", extra(0.0, 0.0, 0.1)),
        ("chi1", extra(0.0, 0.0, 1.0)),
    ];
    let jobs: Vec<(String, Params)> = settings
        .iter()
        .flat_map(|(name, p)| {
            SPEEDS.into_iter().flat_map(move |v| {
                RHOS.into_iter().map(move |r| {
                    (
                        format!("{name}_{v}_{r}"),
                        Params {
                            speed_m_s: v,
                            strike_rho: r,
                            ..*p
                        },
                    )
                })
            })
        })
        .collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..9 {
            s.spawn(|| {
                while let Some((name, p)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match simulate(p) {
                        Ok(o) if !o.diverged => {
                            dump(&format!("{name}_sum"), &o.pressure);
                            dump(&format!("{name}_wire"), &o.wire_force);
                            if p.record_wires {
                                dump(&format!("{name}_strand"), &o.strand_force);
                                dump(&format!("{name}_energy"), &o.wire_energy);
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
