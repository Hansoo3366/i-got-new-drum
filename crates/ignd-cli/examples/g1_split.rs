//! G1: 윗막·아랫막 음압, 스틱 힘, 와이어 힘을 따로 저장(experiments/log.md "분리 출력").
//! 실행: cargo run --release -p ignd-cli --example g1_split → target/out/split/*.f64 (little endian)
use ignd_core::snare::{simulate, Params};
use std::io::Write;

fn dump(name: &str, v: &[f64]) {
    let mut f = std::fs::File::create(format!("target/out/split/{name}.f64")).expect("file");
    for x in v {
        f.write_all(&x.to_le_bytes()).expect("write");
    }
}

fn main() {
    std::fs::create_dir_all("target/out/split").expect("dir");
    let base = Params {
        fs: 96_000.0,
        seconds: 0.3,
        ..Params::default()
    };
    std::thread::scope(|s| {
        for v in [1.0, 5.0, 10.0] {
            for on in [true, false] {
                s.spawn(move || {
                    let o = simulate(&Params {
                        speed_m_s: v,
                        strainer_on: on,
                        ..base
                    })
                    .expect("simulate");
                    let tag = format!("{}_{v}", if on { "on" } else { "off" });
                    dump(&format!("{tag}_batter"), &o.batter_pressure);
                    dump(&format!("{tag}_resonant"), &o.resonant_pressure);
                    dump(&format!("{tag}_sum"), &o.pressure);
                    dump(&format!("{tag}_force"), &o.strike_force);
                    dump(&format!("{tag}_wire"), &o.wire_force);
                });
            }
        }
        for m in [0.017, 0.005, 0.001, 0.0002] {
            s.spawn(move || {
                let o = simulate(&Params {
                    stick_mass_kg: m,
                    contact_stiffness: 1e10,
                    strainer_on: false,
                    seconds: 0.12,
                    ..base
                })
                .expect("simulate");
                let tag = format!("mass_{}mg", (m * 1e6).round());
                dump(&format!("{tag}_batter"), &o.batter_pressure);
                dump(&format!("{tag}_force"), &o.strike_force);
            });
        }
    });
}
