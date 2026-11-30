//! G1 두 막 + 공기 + 와이어의 사전 등록 측정(experiments/log.md).
//! 실행: cargo run --release -p ignd-cli --example g1_snare
use ignd_core::analysis::{diagnose, fft};
use ignd_core::snare::{simulate, Output, Params};
use std::time::Instant;

fn peak(x: &[f64]) -> f64 {
    x.iter().fold(0.0, |m, v| f64::max(m, v.abs()))
}

/// [lo, hi) Hz 대역의 에너지(Hann 창)
fn band_energy(x: &[f64], fs: f64, lo: f64, hi: f64) -> f64 {
    let n = x.len().next_power_of_two();
    let mut re = vec![0.0; n];
    let m = (x.len() - 1) as f64;
    for (i, v) in x.iter().enumerate() {
        let c = ignd_core::math::cos(2.0 * ignd_core::math::PI * i as f64 / m);
        re[i] = v * (0.5 - 0.5 * c);
    }
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let mut e = 0.0;
    for k in 1..n / 2 {
        let f = k as f64 * fs / n as f64;
        if f >= lo && f < hi {
            e += re[k] * re[k] + im[k] * im[k];
        }
    }
    e
}

fn db(a: f64, b: f64) -> f64 {
    10.0 * ignd_core::math::log10(a / b)
}

/// 소리가 닿는 시각(z/c ≈ 2.9 ms)을 뺀 창. 윗막 기준 0 ms가 타격이다.
fn window(x: &[f64], from_ms: f64, to_ms: f64) -> &[f64] {
    let t0 = 1.0 / 343.2;
    let at = |ms: f64| (((ms * 1e-3) + t0) * 48_000.0) as usize;
    &x[at(from_ms)..at(to_ms)]
}

fn run(p: Params) -> Output {
    simulate(&p).expect("simulate")
}

fn main() {
    let base = Params::default();
    println!("## C. 되튐과 D. 와이어 ON/OFF (20줄, 48 kHz)");
    println!("속도 | 타격 피크 0-3 ms | 되튐 피크 5-20 ms | ON/OFF 2-10k(0-30 ms) | ON 피크 전체 | C 판정 | D 판정");
    for speed_m_s in [1.0, 5.0, 10.0] {
        let on = run(Params { speed_m_s, ..base });
        let off = run(Params {
            speed_m_s,
            strainer_on: false,
            ..base
        });
        let strike = peak(window(&on.pressure, 0.0, 3.0));
        let slap = peak(window(&on.pressure, 5.0, 20.0));
        let high = |o: &Output| band_energy(window(&o.pressure, 0.0, 30.0), 48_000.0, 2e3, 1e4);
        let gain = db(high(&on), high(&off));
        println!(
            "{speed_m_s} | {strike:.1} | {slap:.1} | {gain:+.1} dB | {:.1} | {} | {}",
            peak(&on.pressure),
            if speed_m_s != 5.0 {
                "-"
            } else if slap <= strike {
                "통과"
            } else {
                "실패"
            },
            if gain > 0.0 { "통과" } else { "실패" }
        );
    }
    let on = run(base);
    let off = run(Params {
        strainer_on: false,
        ..base
    });
    println!("\n## 참고: 와이어 접촉·힘, 막 변위");
    println!(
        "와이어 접촉 {} / 최대 힘 {:.3} N / 아랫막 노드 {} / 윗막 노드 {}",
        on.wire_contacts, on.peak_wire_force, on.resonant_nodes, on.batter_nodes
    );
    println!(
        "윗막 부피 변위 최대 {:.3e} m^3, 아랫막 {:.3e} (OFF {:.3e})",
        peak(&on.batter_volume),
        peak(&on.resonant_volume),
        peak(&off.resonant_volume)
    );
    for (name, o) in [("ON", &on), ("OFF", &off)] {
        let d = diagnose(&o.pressure, 48_000).expect("diagnose");
        println!(
            "{name}: 피크 {:.1} Pa, 센트로이드 {:.0} Hz, 어택 {:.2} ms, 상위 모드 {:?}",
            d.peak,
            d.spectral_centroid_hz,
            d.attack_rise_ms,
            d.mode_peaks
                .iter()
                .take(5)
                .map(|m| (m.hz.round(), m.level_db.round()))
                .collect::<Vec<_>>()
        );
        let w = window(&o.pressure, 0.0, 30.0);
        println!(
            "   0-30 ms 대역 에너지: <500 {:.0}%, 500-2k {:.0}%, 2-10k {:.1}%",
            100.0 * band_energy(w, 48e3, 60.0, 500.0) / band_energy(w, 48e3, 60.0, 12e3),
            100.0 * band_energy(w, 48e3, 500.0, 2e3) / band_energy(w, 48e3, 60.0, 12e3),
            100.0 * band_energy(w, 48e3, 2e3, 1e4) / band_energy(w, 48e3, 60.0, 12e3)
        );
    }

    println!("\n## E. 속도: 9타 x 0.5 s, 9스레드, 20줄 (합격선 2 s, 5회 모두)");
    let mut all = true;
    for r in 1..=5 {
        let t = Instant::now();
        std::thread::scope(|s| {
            for hit in 0..9 {
                s.spawn(move || {
                    run(Params {
                        speed_m_s: 1.0 + f64::from(hit),
                        ..Params::default()
                    })
                });
            }
        });
        let secs = t.elapsed().as_secs_f64();
        all &= secs <= 2.0;
        println!("{r}회 | {secs:.2} s");
    }
    println!("E 판정: {}", if all { "통과" } else { "실패" });

    // 들어보기: 앞 1.5 s 무음, OFF와 ON은 같은 배율
    let scale = 0.7 * 32767.0 / peak(&on.pressure).max(peak(&off.pressure));
    std::fs::create_dir_all("target/out").expect("target/out");
    for (name, o) in [("g1_two_heads_off", &off), ("g1_two_heads_on", &on)] {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(format!("target/out/{name}.wav"), spec).expect("wav");
        for v in std::iter::repeat_n(0.0, 72_000)
            .chain(o.pressure.iter().copied())
            .chain(std::iter::repeat_n(0.0, 24_000))
        {
            let s = (v * scale).round() as i16;
            w.write_sample(s).expect("wav");
            w.write_sample(s).expect("wav");
        }
        w.finalize().expect("wav");
    }
}
