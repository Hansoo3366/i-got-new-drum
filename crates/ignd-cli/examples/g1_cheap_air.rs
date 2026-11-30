//! G1 1단계: 싼 바깥 공기(experiments/log.md "1단계"). 결과: target/out/cheap_air/*.f64 (little endian, 96 kHz)
//! 실행: cargo run --release -p ignd-cli --example g1_cheap_air, 이어서 experiments/tools/cheap_air_report.py
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

fn dump(name: &str, v: &[f64]) {
    let mut f = std::fs::File::create(format!("target/out/cheap_air/{name}.f64")).expect("file");
    for x in v {
        f.write_all(&x.to_le_bytes()).expect("write");
    }
}

fn main() {
    std::fs::create_dir_all("target/out/cheap_air").expect("dir");
    let outside = |layers, graded| AirVolume {
        inside: false,
        outside: true,
        margin_m: 0.12,
        absorbing: true,
        layers,
        graded,
        wall_mass: false,
    };
    // A0: 같은 막 격자의 균일 공동, A2: CFL 격자의 바깥 공기, B4: 성긴 바깥 공기
    let settings = [
        (
            "A0",
            AirVolume {
                inside: false,
                outside: false,
                margin_m: 0.12,
                absorbing: true,
                layers: None,
                graded: false,
                wall_mass: false,
            },
        ),
        ("A2", outside(None, false)),
        ("B4", outside(Some(4), true)),
    ];
    if std::env::args().nth(1).as_deref() == Some("listen") {
        // 청취용 0.5 s(5 m/s, r/R 0.3, ON): 이전 기본(A0)과 성긴 바깥 공기(B4)
        for (name, air) in [("A0", settings[0].1), ("B4", settings[2].1)] {
            let o = simulate(&Params {
                fs: 96_000.0,
                seconds: 0.5,
                strainer_on: true,
                air_volume: Some(air),
                ..Params::default()
            })
            .expect("simulate");
            dump(&format!("listen_{name}"), &o.pressure);
        }
        return;
    }
    // 방법 C(균등 성긴 격자 + 반 칸 질량)와 대조. ON은 종소리 검사(V5)를 위해 0.42 s
    let coarse = |layers| AirVolume {
        wall_mass: true,
        ..outside(Some(layers), false)
    };
    let settings = if std::env::args().nth(1).as_deref() == Some("c") {
        vec![
            ("C4", coarse(4)),
            ("C6", coarse(6)),
            ("C8", coarse(8)),
            ("A0", settings[0].1),
            ("B4", settings[2].1),
        ]
    } else {
        settings.to_vec()
    };
    let long = std::env::args().nth(1).as_deref() == Some("c");
    let mut jobs = Vec::new();
    for (name, air) in settings {
        for strainer_on in [true, false] {
            for speed_m_s in [1.0, 5.0, 10.0] {
                for strike_rho in [0.0, 0.15, 0.3, 0.45, 0.6] {
                    let tag = match (long, strainer_on) {
                        (true, true) => "longon",
                        (_, true) => "on",
                        (_, false) => "off",
                    };
                    jobs.push((
                        format!("{name}_{tag}_{speed_m_s}_{strike_rho}"),
                        Params {
                            fs: 96_000.0,
                            seconds: if long && strainer_on { 0.42 } else { 0.16 },
                            strainer_on,
                            speed_m_s,
                            strike_rho,
                            air_volume: Some(air),
                            ..Params::default()
                        },
                    ));
                }
            }
        }
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some((name, p)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match simulate(p) {
                        Ok(o) if !o.diverged => dump(name, &o.pressure),
                        Ok(_) => println!("{name}: 발산"),
                        Err(e) => println!("{name}: {e}"),
                    }
                }
            });
        }
    });
    println!("{} 건", jobs.len());
}
