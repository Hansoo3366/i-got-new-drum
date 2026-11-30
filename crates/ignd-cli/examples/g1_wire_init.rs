//! G1: 와이어 초기 상태(예압·간격·장력 편차)의 사전 등록 측정(experiments/log.md "G1 와이어 초기 상태").
//! 실행: cargo run --release -p ignd-cli --example g1_wire_init [속도...]  → target/out/wire_init/*.f64
use ignd_core::snare::{simulate, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

fn dump(name: &str, v: &[f64]) {
    let mut f = std::fs::File::create(format!("target/out/wire_init/{name}.f64")).expect("file");
    let mut b = Vec::with_capacity(v.len() * 8);
    for x in v {
        b.extend_from_slice(&x.to_le_bytes());
    }
    f.write_all(&b).expect("write");
}

fn main() {
    let args: Vec<f64> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let speeds = if args.is_empty() { vec![5.0] } else { args };
    std::fs::create_dir_all("target/out/wire_init").expect("dir");
    let mut jobs = Vec::new();
    for v in &speeds {
        for d in [0.0, 0.2, 0.5, 1.0] {
            for s in [0.0, 30.0, 100.0] {
                for tau in [0.0, 0.2] {
                    jobs.push((*v, d, s, tau));
                }
            }
        }
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((v, d, s, tau)) = jobs.get(i).copied() else {
                    break;
                };
                let tag = format!("v{v}_d{d}_s{s}_t{tau}");
                match simulate(&Params {
                    fs: 96_000.0,
                    seconds: 0.15,
                    speed_m_s: v,
                    wire_preload_m: d * 1e-3,
                    wire_gap_spread_m: s * 1e-6,
                    wire_tension_spread: tau,
                    ..Params::default()
                }) {
                    Ok(o) => {
                        dump(&format!("{tag}_batter"), &o.batter_pressure);
                        dump(&format!("{tag}_resonant"), &o.resonant_pressure);
                        println!("{tag} 접촉 {} 발산 {}", o.wire_contacts, o.diverged);
                    }
                    Err(e) => println!("{tag} 불가: {e}"),
                }
            });
        }
    });
}
