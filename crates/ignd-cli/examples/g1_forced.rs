//! G1: 정해진 힘 대입(experiments/log.md "G1 힘 대입"). target/out/forced/*.f64
//! 실행: cargo run --release -p ignd-cli --example g1_forced
use ignd_core::math::{sin, PI};
use ignd_core::snare::{simulate, simulate_forced, Params};
use std::io::Write;

const FS: f64 = 96_000.0;
const MODES: [f64; 4] = [400.0, 1000.0, 1730.0, 2770.0];

fn dump(name: &str, v: &[f64]) {
    let mut f = std::fs::File::create(format!("target/out/forced/{name}.f64")).expect("file");
    for x in v {
        f.write_all(&x.to_le_bytes()).expect("write");
    }
}

fn half_sine(t: f64, width: f64) -> f64 {
    if (0.0..width).contains(&t) {
        sin(PI * t / width)
    } else {
        0.0
    }
}

fn ripple(t: f64) -> f64 {
    let mut s = 0.0;
    for f in MODES {
        s += sin(2.0 * PI * f * t);
    }
    1.0 + 0.0375 * s
}

fn main() {
    std::fs::create_dir_all("target/out/forced").expect("dir");
    let base = Params {
        fs: FS,
        seconds: 0.3,
        ..Params::default()
    };
    let model = simulate(&base).expect("simulate");
    let sum = |f: &[f64]| f.iter().fold(0.0, |a, b| a + b) / FS;
    let impulse = sum(&model.strike_force);
    println!("기존 모델의 충격량 {impulse:.4} N·s");
    let n = (0.3 * FS) as usize;
    let shape = |g: &dyn Fn(f64) -> f64| -> Vec<f64> {
        let v: Vec<f64> = (0..n).map(|i| g(i as f64 / FS)).collect();
        let k = impulse / sum(&v);
        v.iter().map(|x| x * k).collect()
    };
    let f1 = shape(&|t| half_sine(t, 6e-3));
    let f2 = shape(&|t| half_sine(t, 3e-3) + 0.5 * half_sine(t, 0.2e-3));
    let f3 = shape(&|t| {
        let rise = 0.2e-3;
        let env = if t < rise {
            let s = sin(0.5 * PI * t / rise);
            s * s
        } else {
            let u = (t - rise) / 3.3e-3;
            if u < 1.0 {
                ignd_core::math::cos(0.5 * PI * u)
            } else {
                0.0
            }
        };
        env * ripple(t)
    });
    let f4 = shape(&|t| half_sine(t, 3.5e-3) * ripple(t));
    // target/out/forced_in/*.f64 의 힘(96 kHz, little endian)을 같은 충격량으로 맞춰 대입한다.
    if let Ok(dir) = std::fs::read_dir("target/out/forced_in") {
        for e in dir.flatten() {
            let bytes = std::fs::read(e.path()).expect("read");
            let raw: Vec<f64> = bytes
                .as_chunks::<8>()
                .0
                .iter()
                .map(|c| f64::from_le_bytes(*c))
                .collect();
            let k = impulse / sum(&raw);
            let f: Vec<f64> = raw.iter().map(|x| x * k).collect();
            let path = e.path();
            let name = path.file_stem().expect("stem").to_string_lossy();
            for on in [true, false] {
                let p = Params {
                    strainer_on: on,
                    ..base
                };
                let o = simulate_forced(&p, &f).expect("forced");
                let tag = if on { "on" } else { "off" };
                dump(&format!("{name}_{tag}_batter"), &o.batter_pressure);
                dump(&format!("{name}_{tag}_resonant"), &o.resonant_pressure);
            }
            dump(&format!("{name}_force"), &f);
            println!(
                "{name} 피크 힘 {:.1} N",
                f.iter().fold(0.0f64, |m, v| m.max(*v))
            );
        }
    }
    // F0의 OFF 대조는 OFF 실행의 힘을 쓴다(와이어가 스틱 힘을 조금 바꾼다).
    let model_off = simulate(&Params {
        strainer_on: false,
        ..base
    })
    .expect("simulate");
    for (name, f) in [
        ("F0", &model.strike_force),
        ("F1", &f1),
        ("F2", &f2),
        ("F3", &f3),
        ("F4", &f4),
    ] {
        for on in [true, false] {
            let p = Params {
                strainer_on: on,
                ..base
            };
            let f = if name == "F0" && !on {
                &model_off.strike_force
            } else {
                f
            };
            let o = simulate_forced(&p, f).expect("forced");
            dump(
                &format!("{name}_{}_batter", if on { "on" } else { "off" }),
                &o.batter_pressure,
            );
            dump(
                &format!("{name}_{}_resonant", if on { "on" } else { "off" }),
                &o.resonant_pressure,
            );
            if name == "F0" {
                let reference = simulate(&p).expect("simulate");
                let pk = reference
                    .batter_pressure
                    .iter()
                    .fold(0.0f64, |m, v| m.max(v.abs()));
                let d = o
                    .batter_pressure
                    .iter()
                    .zip(&reference.batter_pressure)
                    .fold(0.0f64, |m, (a, b)| m.max((a - b).abs()));
                println!(
                    "X1 {} 최대 차이 {:.1e} × 피크",
                    if on { "ON" } else { "OFF" },
                    d / pk
                );
            }
        }
        let pk = f.iter().fold(0.0f64, |m, v| m.max(*v));
        println!("{name} 피크 힘 {pk:.1} N, 충격량 {:.4}", sum(f));
        dump(&format!("{name}_force"), f);
    }
}
