//! G1: 격자·감쇠·스틱 질량 확인(experiments/log.md "G1 격자·감쇠·스틱 질량 확인").
//! 실행: cargo run --release -p ignd-cli --example g1_checks
use ignd_core::analysis::fft;
use ignd_core::math::{cos, PI};
use ignd_core::snare::{simulate, Params};

fn share(x: &[f64], fs: f64) -> f64 {
    let pk = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let i = x.iter().position(|v| v.abs() > 0.02 * pk).unwrap_or(0);
    let w = &x[i..i + (5.0 * fs / 1e3) as usize];
    let n = 1usize << 15;
    let m = (w.len() - 1) as f64;
    let mut re = vec![0.0; n];
    for (i, v) in w.iter().enumerate() {
        re[i] = v * (0.5 - 0.5 * cos(2.0 * PI * i as f64 / m));
    }
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let band = |lo: f64, hi: f64| {
        let mut e = 0.0;
        for k in 1..n / 2 {
            let f = k as f64 * fs / n as f64;
            if f >= lo && f < hi {
                e += re[k] * re[k] + im[k] * im[k];
            }
        }
        e
    };
    100.0 * band(2e3, 1e4) / band(60.0, 12e3)
}

fn row(name: &str, p: Params) {
    for on in [true, false] {
        let o = simulate(&Params {
            strainer_on: on,
            seconds: 0.06,
            ..p
        })
        .expect("simulate");
        println!(
            "{name} | {} | 0-5 ms 2-10k {:.3}% | 노드 {} / {} | 힘 {:.1} N",
            if on { "ON" } else { "OFF" },
            share(&o.pressure, p.fs),
            o.batter_nodes,
            o.resonant_nodes,
            o.strike_force.iter().fold(0.0f64, |m, f| m.max(*f))
        );
    }
}

fn main() {
    println!("## N1 격자");
    for fs in [48e3, 96e3, 192e3] {
        row(
            &format!("{:.0} kHz", fs / 1e3),
            Params {
                fs,
                ..Params::default()
            },
        );
    }
    println!("\n## N2 감쇠 끔 (48 kHz)");
    row(
        "무감쇠",
        Params {
            damping: false,
            ..Params::default()
        },
    );
    println!("\n## N3 스틱 질량 (K = 1e10)");
    for m in [0.017, 0.005, 0.001, 0.0002] {
        row(
            &format!("{:.1} g", m * 1e3),
            Params {
                stick_mass_kg: m,
                contact_stiffness: 1e10,
                ..Params::default()
            },
        );
    }
}
