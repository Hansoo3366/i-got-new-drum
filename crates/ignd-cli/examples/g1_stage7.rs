//! G1 7단계 나: 음높이 정렬(experiments/log.md "7단계 나"). 실행: experiments/tools/stage7_tune.py가 부른다.
//! `probe s` = 5 m/s r/R 0.3, 0.16 s, 윗마이크만 / `run s` = 15조건 0.42 s, 마이크 8개(이름 Q1)
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate_with_mics, Head, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

fn dump(name: &str, v: &[f64]) {
    let mut b = Vec::with_capacity(v.len() * 8);
    for x in v {
        b.extend_from_slice(&x.to_le_bytes());
    }
    std::fs::File::create(format!("target/out/stage7/{name}.f64"))
        .and_then(|mut f| f.write_all(&b))
        .expect("write");
}

fn main() {
    std::fs::create_dir_all("target/out/stage7").expect("dir");
    let args: Vec<String> = std::env::args().collect();
    let scale: f64 = args[2].parse().expect("scale");
    let probe = args[1] == "probe";
    let d = Params::default();
    let (r, depth) = (d.radius_m, d.depth_m);
    let head = |h: Head| Head {
        tension_n_per_m: h.tension_n_per_m * scale,
        ..h
    };
    let all = [
        [0.7 * r, 0.0, 0.05],
        [0.7 * r, 0.0, -depth - 0.05],
        [0.7 * r, 0.0, 0.03],
        [0.7 * r, 0.0, 0.07],
        [0.4 * r, 0.0, 0.05],
        [0.7 * r, 0.0, -depth - 0.03],
        [0.7 * r, 0.0, -depth - 0.07],
        [0.4 * r, 0.0, -depth - 0.05],
    ];
    let mics = if probe { &all[..1] } else { &all[..] };
    let mut jobs = Vec::new();
    let speeds: &[f64] = if probe { &[5.0] } else { &[1.0, 5.0, 10.0] };
    let rhos: &[f64] = if probe {
        &[0.3]
    } else {
        &[0.0, 0.15, 0.3, 0.45, 0.6]
    };
    for &speed_m_s in speeds {
        for &strike_rho in rhos {
            jobs.push((
                if probe {
                    format!("probe_{scale}")
                } else {
                    format!("Q1_{speed_m_s}_{strike_rho}")
                },
                Params {
                    fs: 96_000.0,
                    seconds: if probe { 0.16 } else { 0.42 },
                    speed_m_s,
                    strike_rho,
                    batter: head(d.batter),
                    resonant: head(d.resonant),
                    head_loss: Some((20.0, 5.0e-4)),
                    wire_ends_on_head: true,
                    wire_tension_spread: 0.2,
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
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some((name, p)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match simulate_with_mics(p, mics) {
                        Ok(o) if !o.diverged => {
                            dump(&format!("{name}_dry"), &o.pressure);
                            for (i, m) in o.mics.iter().enumerate() {
                                dump(&format!("{name}_m{i}"), m);
                            }
                            println!("{name}");
                        }
                        Ok(_) => println!("{name}: 발산"),
                        Err(e) => println!("{name}: {e}"),
                    }
                }
            });
        }
    });
}
