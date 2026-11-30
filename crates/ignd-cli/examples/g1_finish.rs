//! G1 마무리의 사전 등록 측정 F1, F2(experiments/log.md "G1 마무리").
//! 실행: cargo run --release -p ignd-cli --example g1_finish
use ignd_core::analysis::fft;
use ignd_core::math::{cos, log10, PI};
use ignd_core::performance::{perform, Performance, Strike};
use ignd_core::snare::{Output, Params};

fn band(x: &[f64], lo: f64, hi: f64) -> f64 {
    let n = x.len().next_power_of_two();
    let m = (x.len() - 1) as f64;
    let mut re = vec![0.0; n];
    for (i, v) in x.iter().enumerate() {
        re[i] = v * (0.5 - 0.5 * cos(2.0 * PI * i as f64 / m));
    }
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let mut e = 0.0;
    for k in 1..n / 2 {
        let f = k as f64 * 48_000.0 / n as f64;
        if f >= lo && f < hi {
            e += re[k] * re[k] + im[k] * im[k];
        }
    }
    e
}

fn run(p: Params, hits: &[(f64, f64)]) -> Output {
    let strikes = hits
        .iter()
        .map(|(t, v)| Strike {
            time_s: *t,
            position: [0.0, 0.3],
            speed_m_s: *v,
        })
        .collect();
    perform(
        &p,
        &Performance {
            strikes,
            switches: vec![],
        },
    )
    .expect("perform")
}

fn main() {
    println!("## F1: 2-10 kHz 에너지(0-30 ms, 도달 시각부터)");
    for v in [1.0, 5.0, 10.0] {
        let e = |on: bool| {
            let o = run(
                Params {
                    strainer_on: on,
                    seconds: 0.05,
                    ..Params::default()
                },
                &[(0.0, v)],
            );
            let a = (48_000.0 / 343.2) as usize;
            band(&o.pressure[a..a + 1440], 2e3, 1e4)
        };
        println!(
            "{v} m/s: ON/OFF {:+.1} dB",
            10.0 * log10(e(true) / e(false))
        );
    }
    println!("\n## F2: 연타 0.1 s 간격, 둘째 타 뒤 0.3 s의 rms 차이 / 합");
    for on in [true, false] {
        for v in [1.0, 5.0, 10.0] {
            let p = Params {
                strainer_on: on,
                seconds: 0.4,
                ..Params::default()
            };
            let both = run(p, &[(0.0, v), (0.1, v)]);
            let one = run(p, &[(0.0, v)]);
            let s = 4800;
            let (mut num, mut den) = (0.0, 0.0);
            for i in s..one.pressure.len() {
                let sum = one.pressure[i] + one.pressure[i - s];
                num += (both.pressure[i] - sum) * (both.pressure[i] - sum);
                den += sum * sum;
            }
            println!(
                "{} {v} m/s: {:.2}%",
                if on { "ON" } else { "OFF" },
                100.0 * ignd_core::math::sqrt(num / den)
            );
        }
    }
    println!("\n## 연주 엔진 속도(F7 조건: 48 kHz, 9타 x 0.5 s, 9스레드)");
    for r in 1..=5 {
        let t = std::time::Instant::now();
        std::thread::scope(|s| {
            for hit in 0..9 {
                s.spawn(move || {
                    run(
                        Params {
                            seconds: 0.5,
                            ..Params::default()
                        },
                        &[(0.0, 1.0 + f64::from(hit))],
                    )
                });
            }
        });
        println!("{r}회 | {:.2} s", t.elapsed().as_secs_f64());
    }
}
