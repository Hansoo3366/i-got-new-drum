//! G1: 스틱 굽힘(A)과 와이어 물성(B)의 사전 등록 측정(experiments/log.md "G1 스틱과 와이어 물성").
//! 실행: cargo run --release -p ignd-cli --example g1_stick_wire
use ignd_core::analysis::fft;
use ignd_core::math::{cos, log10, PI};
use ignd_core::snare::{simulate, Output, Params, Wire};
use std::sync::Mutex;

const FS: f64 = 48_000.0;

fn peak(x: &[f64]) -> f64 {
    x.iter().fold(0.0, |m, v| f64::max(m, v.abs()))
}

fn window(x: &[f64], from_ms: f64, to_ms: f64) -> &[f64] {
    let at = |ms: f64| ((ms * 1e-3 + 1.0 / 343.2) * FS) as usize;
    &x[at(from_ms)..at(to_ms)]
}

/// [lo, hi) Hz 대역 에너지(Hann)
fn band(x: &[f64], lo: f64, hi: f64) -> f64 {
    let n = 8192usize.max(x.len().next_power_of_two());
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

fn share(x: &[f64], from: f64, to: f64) -> f64 {
    let w = window(x, from, to);
    100.0 * band(w, 2e3, 1e4) / band(w, 60.0, 12e3)
}

/// (첫 접촉부터 마지막 접촉까지의 시간 ms, 첫 접촉 구간 길이 ms, 정점 힘 N, 국소 최소의 상대 깊이)
fn contact(force: &[f64]) -> (f64, f64, f64, f64) {
    let first = force.iter().position(|f| *f > 0.0).unwrap_or(0);
    let last = force.iter().rposition(|f| *f > 0.0).unwrap_or(0);
    let seg = force[first..].iter().take_while(|f| **f > 0.0).count();
    // 국소 최소: 첫 접촉 구간 안에서 양옆의 극대보다 낮은 정도(얕은 쪽 기준)
    let s = &force[first..first + seg];
    let mut dip = 0.0f64;
    for i in 1..s.len().saturating_sub(1) {
        if s[i] < s[i - 1] && s[i] <= s[i + 1] {
            let left = s[..i].iter().copied().fold(0.0, f64::max);
            let right = s[i..].iter().copied().fold(0.0, f64::max);
            dip = dip.max(1.0 - s[i] / left.min(right));
        }
    }
    let ms = |n: usize| n as f64 / FS * 1e3;
    (ms(last - first + 1), ms(seg), peak(force), dip)
}

fn run(p: Params) -> Output {
    simulate(&p).expect("simulate")
}

/// 되튐 ≤ 타격 판정에 쓰는 (타격 피크, 되튐 피크, 되튐 시각 ms)
fn slap(o: &Output) -> (f64, f64, f64) {
    let w = window(&o.pressure, 5.0, 20.0);
    let at = w
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .map_or(0, |(i, _)| i);
    (
        peak(window(&o.pressure, 0.0, 3.0)),
        peak(w),
        5.0 + at as f64 / FS * 1e3,
    )
}

fn main() {
    let stick = Params {
        stick_mass_kg: 0.01325,
        stick_bending: true,
        ..Params::default()
    };
    println!("## A. 스틱 굽힘");
    for (name, base) in [("현재 17 g", Params::default()), ("굽힘 M/4", stick)] {
        println!("\n[{name}] 중앙 타격(r/R=0), 속도별: 접촉 전체 ms / 첫 구간 ms / 정점 N / 국소 최소 깊이");
        for v in [1.0, 5.0, 6.5, 10.0] {
            let o = run(Params {
                speed_m_s: v,
                strike_rho: 0.0,
                strainer_on: false,
                ..base
            });
            let (total, seg, f, dip) = contact(&o.strike_force);
            println!(
                "{v:>4} m/s | {total:.2} | {seg:.2} | {f:.1} | {:.1}%",
                100.0 * dip
            );
        }
        let on = run(base);
        let (st, sl, ms) = slap(&on);
        let f = contact(&on.strike_force);
        println!(
            "r/R=0.3, 5 m/s ON: 타격 {st:.1} Pa, 되튐 {sl:.1} Pa @ {ms:.1} ms | 2-10k: 0-5 {:.2}%, 5-20 {:.2}%, 20-50 {:.2}% | 힘 {:.1} N, 접촉 {:.2} ms",
            share(&on.pressure, 0.0, 5.0),
            share(&on.pressure, 5.0, 20.0),
            share(&on.pressure, 20.0, 50.0),
            f.2,
            f.0
        );
        let off = run(Params {
            strainer_on: false,
            ..base
        });
        println!(
            "  OFF 0-5 ms 2-10k {:.2}%, 힘의 2-10k {:.3}%",
            share(&off.pressure, 0.0, 5.0),
            100.0 * band(&on.strike_force[..2400], 2e3, 1e4)
                / band(&on.strike_force[..2400], 60.0, 12e3)
        );
        println!(
            "  ON/OFF 2-10k 0-30 ms: {:+.1} dB",
            10.0 * log10(
                band(window(&on.pressure, 0.0, 30.0), 2e3, 1e4)
                    / band(window(&off.pressure, 0.0, 30.0), 2e3, 1e4)
            )
        );
    }
    println!("\n## B. 와이어 물성 16조합 (되튐 ≤ 타격, 5 m/s)");
    for (name, base) in [("스틱 현재", Params::default()), ("스틱 굽힘", stick)] {
        println!("\n[{name}] T N | ρ g/m | 타격 Pa | 되튐 Pa @ ms | 비 | 2-10k 5-20 ms | 판정");
        let jobs: Vec<(f64, f64)> = [0.5, 2.0, 5.0, 30.0]
            .iter()
            .flat_map(|t| [0.8e-3, 1.6e-3, 3.0e-3, 6.0e-3].map(|d| (*t, d)))
            .collect();
        let out = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for chunk in jobs.chunks(4) {
                for (t, d) in chunk.iter().copied() {
                    let out = &out;
                    s.spawn(move || {
                        let p = Params {
                            wire: Wire {
                                tension_n: t,
                                density_kg_m: d,
                                ..Wire::default()
                            },
                            ..base
                        };
                        let r = simulate(&p).map(|o| {
                            let (a, b, ms) = slap(&o);
                            (a, b, ms, share(&o.pressure, 5.0, 20.0), o.diverged)
                        });
                        out.lock().expect("lock").push((t, d, r));
                    });
                }
            }
        });
        let mut rows = out.into_inner().expect("rows");
        rows.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).expect("order"));
        let mut passed = 0;
        for (t, d, r) in rows {
            match r {
                Ok((a, b, ms, sh, div)) => {
                    let ok = b <= a && !div;
                    passed += usize::from(ok);
                    println!(
                        "{t} | {:.1} | {a:.1} | {b:.1} @ {ms:.1} | {:.2} | {sh:.1}% | {}{}",
                        d * 1e3,
                        b / a,
                        if ok { "통과" } else { "실패" },
                        if div { " (발산)" } else { "" }
                    );
                }
                Err(e) => println!("{t} | {:.1} | 불가: {e}", d * 1e3),
            }
        }
        println!("통과 {passed}/16");
    }
}
