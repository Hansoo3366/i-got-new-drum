//! G1: 축 밖 관측 위치의 사전 등록 측정(experiments/log.md "G1 축 밖 청취 위치").
//! 실행: cargo run --release -p ignd-cli --example g1_offaxis
use ignd_core::analysis::fft;
use ignd_core::math::{cos, sin, PI};
use ignd_core::snare::{simulate_with, Output, Params};

const FS: f64 = 48_000.0;

fn peak(x: &[f64]) -> f64 {
    x.iter().fold(0.0, |m, v| f64::max(m, v.abs()))
}

fn window(x: &[f64], from_ms: f64, to_ms: f64) -> &[f64] {
    let at = |ms: f64| ((ms * 1e-3 + 1.0 / 343.2) * FS) as usize;
    &x[at(from_ms)..at(to_ms)]
}

/// Hann 창의 전력 스펙트럼 (주파수 간격 FS/n)
fn power(x: &[f64], n: usize) -> Vec<f64> {
    let m = (x.len() - 1) as f64;
    let mut re = vec![0.0; n];
    for (i, v) in x.iter().enumerate() {
        re[i] = v * (0.5 - 0.5 * cos(2.0 * PI * i as f64 / m));
    }
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}

fn band(p: &[f64], n: usize, lo: f64, hi: f64) -> f64 {
    let mut e = 0.0;
    for (k, v) in p.iter().enumerate().skip(1) {
        let f = k as f64 * FS / n as f64;
        if f >= lo && f < hi {
            e += v;
        }
    }
    e
}

fn high_share(x: &[f64], from: f64, to: f64) -> f64 {
    let w = window(x, from, to);
    let n = 8192usize.max(w.len().next_power_of_two());
    let p = power(w, n);
    100.0 * band(&p, n, 2e3, 1e4) / band(&p, n, 60.0, 12e3)
}

/// 20–250 ms, 100–1500 Hz에서 최고점 −30 dB 안의 국소 최대 수
fn peak_count(x: &[f64]) -> usize {
    let n = 1 << 17;
    let p = power(window(x, 20.0, 250.0), n);
    let idx = |f: f64| (f * n as f64 / FS) as usize;
    let (a, b) = (idx(100.0), idx(1500.0));
    let top = p[a..b].iter().fold(0.0f64, |m, v| m.max(*v));
    (a..b)
        .filter(|k| p[*k] > p[k - 1] && p[*k] >= p[k + 1] && p[*k] > top * 1e-3)
        .count()
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    0.5 * (v[(v.len() - 1) / 2] + v[v.len() / 2])
}

fn main() {
    let mut probes = vec![[0.0, 0.0, 1.0]];
    let mut names = vec!["축상".to_string()];
    for theta in [30.0, 45.0, 60.0] {
        for phi in [0.0, 45.0, 90.0] {
            let (t, f) = (theta * PI / 180.0, phi * PI / 180.0);
            probes.push([sin(t) * cos(f), sin(t) * sin(f), cos(t)]);
            names.push(format!("θ{theta:.0} φ{phi:.0}"));
        }
    }
    let run = |on: bool| -> Output {
        simulate_with(
            &Params {
                strainer_on: on,
                ..Params::default()
            },
            &probes,
        )
        .expect("simulate")
    };
    let (on, off) = (run(true), run(false));
    for (name, o) in [("ON", &on), ("OFF", &off)] {
        let d = o.pressure.iter().zip(&o.probes[0]);
        let diff = d.fold(0.0f64, |m, (a, b)| m.max((a - b).abs()));
        println!(
            "O1 {name}: θ=0 최대 차이 {:.2e} × 피크 (합격선 1e-9)",
            diff / peak(&o.pressure)
        );
    }
    println!("\n위치 | ON 0-5 2-10k % | ON 5-20 % | ON 20-50 % | OFF 0-5 % | ON 0-30 레벨 vs 축상 dB | OFF 봉우리 수 | ON 봉우리 수 | ON 피크 Pa");
    let level = |x: &[f64]| {
        let p = power(window(x, 0.0, 30.0), 8192);
        band(&p, 8192, 60.0, 12e3)
    };
    let mut rows = Vec::new();
    for i in 0..probes.len() {
        let (a, b) = (&on.probes[i], &off.probes[i]);
        let h = high_share(a, 0.0, 5.0);
        let n = peak_count(b);
        rows.push((h, n as f64));
        println!(
            "{} | {:.2} | {:.2} | {:.2} | {:.3} | {:+.1} | {} | {} | {:.1}",
            names[i],
            h,
            high_share(a, 5.0, 20.0),
            high_share(a, 20.0, 50.0),
            high_share(b, 0.0, 5.0),
            10.0 * ignd_core::math::log10(level(a) / level(&on.probes[0])),
            n,
            peak_count(a),
            peak(a)
        );
    }
    let h1 = median(rows[1..].iter().map(|r| r.0).collect());
    let h2 = median(rows[1..].iter().map(|r| r.1).collect());
    println!(
        "\nH1: 축 밖 중앙값 {h1:.3}% (축상 {:.3}%, 합격선 1%) → {}",
        rows[0].0,
        if h1 >= 1.0 { "통과" } else { "실패" }
    );
    println!(
        "H2: 봉우리 중앙값 {h2} (축상 {}, 합격선 2배) → {}",
        rows[0].1,
        if h2 >= 2.0 * rows[0].1 {
            "통과"
        } else {
            "실패"
        }
    );

    // 들어보기: 축상 ON과 θ45 φ45 ON(미리 정한 위치)을 같은 배율로
    let pick = names.iter().position(|s| s == "θ45 φ45").expect("pick");
    let scale = 0.7 * 32767.0 / peak(&on.probes[0]).max(peak(&on.probes[pick]));
    std::fs::create_dir_all("target/out").expect("target/out");
    for (name, x) in [
        ("g1_offaxis_on_axis", &on.probes[0]),
        ("g1_offaxis_on_45", &on.probes[pick]),
        ("g1_offaxis_off_45", &off.probes[pick]),
    ] {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(format!("target/out/{name}.wav"), spec).expect("wav");
        for v in std::iter::repeat_n(0.0, 72_000)
            .chain(x.iter().copied())
            .chain(std::iter::repeat_n(0.0, 24_000))
        {
            let s = (v * scale).round() as i16;
            w.write_sample(s).expect("wav");
            w.write_sample(s).expect("wav");
        }
        w.finalize().expect("wav");
    }
}
