//! G1: 장력 변조의 사전 등록 측정(experiments/log.md "G1 장력 변조").
//! 실행: cargo run --release -p ignd-cli --example g1_tension
use ignd_core::analysis::fft;
use ignd_core::math::{cos, PI};
use ignd_core::snare::{simulate, Params};
use std::sync::Mutex;

const FS: f64 = 96_000.0;

fn band(x: &[f64], lo: f64, hi: f64) -> f64 {
    let n = 1usize << 14;
    let m = (x.len() - 1) as f64;
    let mut re = vec![0.0; n];
    for (i, v) in x.iter().enumerate() {
        re[i] = v * (0.5 - 0.5 * cos(2.0 * PI * i as f64 / m));
    }
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let mut e = 0.0;
    for k in 1..n / 2 {
        let f = k as f64 * FS / n as f64;
        if f >= lo && f < hi {
            e += re[k] * re[k] + im[k] * im[k];
        }
    }
    e
}

fn share(x: &[f64], a: f64, b: f64) -> f64 {
    let pk = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let i = x.iter().position(|v| v.abs() > 0.02 * pk).unwrap_or(0);
    let w = &x[i + (a * FS / 1e3) as usize..i + (b * FS / 1e3) as usize];
    100.0 * band(w, 2e3, 1e4) / band(w, 60.0, 12e3)
}

fn main() {
    let etas = [0.0, 2.45e5, 4.9e5, 9.8e5];
    let speeds = [1.0, 5.0, 10.0];
    let table = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for (ei, eta) in etas.iter().enumerate() {
            for (vi, v) in speeds.iter().enumerate() {
                for on in [true, false] {
                    let table = &table;
                    s.spawn(move || {
                        let o = simulate(&Params {
                            fs: FS,
                            seconds: 0.06,
                            speed_m_s: *v,
                            strainer_on: on,
                            tension_modulation: *eta,
                            tension_headroom: 4.0,
                            ..Params::default()
                        })
                        .expect("simulate");
                        table.lock().expect("lock").push((
                            ei,
                            vi,
                            on,
                            share(&o.pressure, 0.0, 5.0),
                            share(&o.pressure, 5.0, 20.0),
                            o.peak_tension_ratio,
                            o.tension_overrun,
                            o.diverged,
                            o.strike_force.iter().fold(0.0f64, |m, f| m.max(*f)),
                        ));
                    });
                }
            }
        }
    });
    let mut rows = table.into_inner().expect("rows");
    rows.sort_by_key(|r| (r.0, r.1, !r.2));
    println!("η | 속도 | ON/OFF | 0-5 % | 5-20 % | T_max/T0 | 초과 스텝 | 힘 N");
    for r in &rows {
        println!(
            "{:.2e} | {} | {} | {:.3} | {:.2} | {:.2} | {} {} | {:.1}",
            etas[r.0],
            speeds[r.1],
            if r.2 { "ON" } else { "OFF" },
            r.3,
            r.4,
            r.5,
            r.6,
            if r.7 { "발산" } else { "" },
            r.8
        );
    }
    println!("\nη | T2 밝아짐(10/1, ON) | T3 5 m/s ON");
    for (ei, eta) in etas.iter().enumerate() {
        let g = |vi: usize| {
            rows.iter()
                .find(|r| r.0 == ei && r.1 == vi && r.2)
                .expect("row")
                .3
        };
        let ok = g(0) < g(1) && g(1) < g(2) && g(2) >= 2.0 * g(0);
        let overrun: usize = rows.iter().filter(|r| r.0 == ei).map(|r| r.6).sum();
        println!(
            "{eta:.2e} | {} ({:.2}배) | {} ({:.3}%) | 초과 스텝 합 {}",
            if ok { "통과" } else { "실패" },
            g(2) / g(0),
            if g(1) >= 1.1 { "통과" } else { "실패" },
            g(1),
            overrun
        );
    }
}
