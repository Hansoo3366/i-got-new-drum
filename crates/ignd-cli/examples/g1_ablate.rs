//! G1 정리 1: 빼기 시험(experiments/log.md "정리 1"). 결과: target/out/ablate/*_{dry,m0,m1}.f64 (96 kHz)
//! 실행: cargo run --release -p ignd-cli --example g1_ablate [구성 이름 또는 이름_속도_위치 …]
use ignd_core::air::AirVolume;
use ignd_core::snare::{simulate_with_mics, Head, Params};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

const SCALE: f64 = 1.3694;

fn dump(name: &str, v: &[f64]) {
    let mut b = Vec::with_capacity(v.len() * 8);
    for x in v {
        b.extend_from_slice(&x.to_le_bytes());
    }
    std::fs::File::create(format!("target/out/ablate/{name}.f64"))
        .and_then(|mut f| f.write_all(&b))
        .expect("write");
}

fn main() {
    std::fs::create_dir_all("target/out/ablate").expect("dir");
    let only: Vec<String> = std::env::args().skip(1).collect();
    let d = Params::default();
    let head = |h: Head| Head {
        tension_n_per_m: h.tension_n_per_m * SCALE,
        ..h
    };
    let mics = [
        [0.7 * d.radius_m, 0.0, 0.05],
        [0.7 * d.radius_m, 0.0, -d.depth_m - 0.05],
    ];
    let mut jobs = Vec::new();
    // 이름, 안쪽 3차원, 끝 부착, 장력 편차, 성긴 공기
    for (name, inside, attached, spread, coarse) in [
        ("F", true, true, 0.2, false),
        ("Fi", false, true, 0.2, false),
        ("Fe", true, false, 0.2, false),
        ("Fd", true, true, 0.0, false),
        ("Fc", true, true, 0.2, true),
        ("Fci", false, true, 0.2, true),
        // 정리 1b·1c: 끝 부착과 장력 편차를 함께 뺀 것
        ("S", true, false, 0.0, false),
        ("Sc", true, false, 0.0, true),
        ("Sci", false, false, 0.0, true),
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
                    wire_ends_on_head: attached,
                    wire_tension_spread: spread,
                    air_viscosity_m: 2.0e-6,
                    air_volume: Some(AirVolume {
                        inside,
                        outside: true,
                        margin_m: 0.12,
                        absorbing: true,
                        layers: coarse.then_some(8),
                        graded: false,
                        wall_mass: coarse,
                    }),
                    ..d
                },
            ));
        }
    }
    // 인자는 전체 이름(F_5_0.6) 또는 구성 이름(S). 없으면 정리 1의 다섯(F는 7단계 파일을 쓴다)
    jobs.retain(|(n, _)| {
        let variant = n.split('_').next().unwrap_or("");
        if only.is_empty() {
            !matches!(variant, "F" | "S" | "Sc" | "Sci")
        } else {
            only.iter().any(|o| o == n || o == variant)
        }
    });
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some((name, p)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match simulate_with_mics(p, &mics) {
                        Ok(o) if !o.diverged => {
                            dump(&format!("{name}_dry"), &o.pressure);
                            for (i, m) in o.mics.iter().enumerate() {
                                dump(&format!("{name}_m{i}"), m);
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
