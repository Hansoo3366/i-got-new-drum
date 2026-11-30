//! G1: 접촉 강성의 사전 등록 측정(experiments/log.md "G1 접촉 강성").
//! 실행: cargo run --release -p ignd-cli --example g1_contact
use ignd_core::analysis::fft;
use ignd_core::math::{cos, PI};
use ignd_core::snare::{simulate, Params};
use std::sync::Mutex;

const FS: f64 = 48_000.0;

fn band(x: &[f64], lo: f64, hi: f64) -> f64 {
    let n = 8192;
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

/// 시작 = 피크의 2%를 처음 넘는 샘플. 그 뒤 [a, b) ms 구간
fn window(x: &[f64], a: f64, b: f64) -> &[f64] {
    let pk = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let i = x.iter().position(|v| v.abs() > 0.02 * pk).unwrap_or(0);
    &x[i + (a * FS / 1e3) as usize..i + (b * FS / 1e3) as usize]
}

fn share(x: &[f64], a: f64, b: f64) -> f64 {
    let w = window(x, a, b);
    100.0 * band(w, 2e3, 1e4) / band(w, 60.0, 12e3)
}

fn peak(x: &[f64]) -> f64 {
    x.iter().fold(0.0, |m, v| f64::max(m, v.abs()))
}

struct Row {
    contact: f64,
    force: f64,
    h05: f64,
    h520: f64,
    h2050: f64,
    slap: f64,
}

fn main() {
    let ks = [1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10];
    let speeds = [1.0, 2.0, 5.0, 10.0];
    println!("## 안정성(무감쇠 드리프트 / 감쇠 스텝 증가, 0.1 s)");
    for k in ks {
        let mut line = format!("K {k:.0e}");
        for v in [1.0, 10.0] {
            for damping in [false, true] {
                let p = Params {
                    speed_m_s: v,
                    damping,
                    seconds: 0.1,
                    record_energy: true,
                    contact_stiffness: k,
                    ..Params::default()
                };
                let o = simulate(&p).expect("simulate");
                let bad = o.diverged
                    || if damping {
                        o.max_step_increase >= 1e-11
                    } else {
                        o.energy_drift >= 1e-9
                    };
                line += &format!(
                    " | {v} m/s {} {:.1e}{}",
                    if damping { "감쇠" } else { "무감쇠" },
                    if damping {
                        o.max_step_increase
                    } else {
                        o.energy_drift
                    },
                    if bad { " 실패" } else { "" }
                );
            }
        }
        println!("{line}");
    }
    let table: Mutex<Vec<(usize, usize, Row)>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for (ki, k) in ks.iter().enumerate() {
            for (vi, v) in speeds.iter().enumerate() {
                let table = &table;
                s.spawn(move || {
                    let o = simulate(&Params {
                        speed_m_s: *v,
                        contact_stiffness: *k,
                        ..Params::default()
                    })
                    .expect("simulate");
                    let first = o.strike_force.iter().position(|f| *f > 0.0).unwrap_or(0);
                    let last = o.strike_force.iter().rposition(|f| *f > 0.0).unwrap_or(0);
                    let row = Row {
                        contact: (last - first + 1) as f64 / FS * 1e3,
                        force: peak(&o.strike_force),
                        h05: share(&o.pressure, 0.0, 5.0),
                        h520: share(&o.pressure, 5.0, 20.0),
                        h2050: share(&o.pressure, 20.0, 50.0),
                        slap: peak(window(&o.pressure, 5.0, 20.0))
                            / peak(window(&o.pressure, 0.0, 3.0)),
                    };
                    table.lock().expect("lock").push((ki, vi, row));
                });
            }
        }
    });
    let mut rows = table.into_inner().expect("rows");
    rows.sort_by_key(|r| (r.0, r.1));
    println!("\nK | 속도 | 접촉 ms | 정점 N | 2-10k % 0-5 / 5-20 / 20-50 | 되튐 비");
    for (ki, vi, r) in &rows {
        println!(
            "{:.0e} | {} | {:.2} | {:.1} | {:.3} / {:.2} / {:.2} | {:.2}",
            ks[*ki], speeds[*vi], r.contact, r.force, r.h05, r.h520, r.h2050, r.slap
        );
    }
    println!("\nK | K1 접촉 감소 | K2 밝아짐(10/1) | K3 5 m/s ≥ 1.1% | K4 접촉 3-8 ms");
    for (ki, k) in ks.iter().enumerate() {
        let r: Vec<&Row> = rows.iter().filter(|x| x.0 == ki).map(|x| &x.2).collect();
        let k1 = r.windows(2).all(|w| w[1].contact < w[0].contact)
            && r[3].contact <= 0.98 * r[0].contact;
        let k2 = r.windows(2).all(|w| w[1].h05 > w[0].h05) && r[3].h05 >= 2.0 * r[0].h05;
        println!(
            "{k:.0e} | {} ({:.2} → {:.2}) | {} ({:.2}배) | {} ({:.2}%) | {} ({:.2} ms)",
            if k1 { "통과" } else { "실패" },
            r[0].contact,
            r[3].contact,
            if k2 { "통과" } else { "실패" },
            r[3].h05 / r[0].h05,
            if r[2].h05 >= 1.1 { "통과" } else { "실패" },
            r[2].h05,
            if (3.0..=8.0).contains(&r[2].contact) {
                "통과"
            } else {
                "실패"
            },
            r[2].contact
        );
    }
}
