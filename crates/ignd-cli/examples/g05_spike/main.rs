//! G0.5 솔버 스파이크. 실행: cargo run --release -p ignd-cli --example g05_spike
mod common;
mod fdtd;
mod modal;

use common::{Case, Outcome};
use ignd_core::analysis::diagnose;
use modal::{Coupling, Setup};
use std::time::Instant;

type Runner = Box<dyn Fn(&Case) -> Outcome>;

fn modal_runner(coupling: Coupling, cutoff_hz: f64, wire_points: usize) -> Runner {
    Box::new(move |c| {
        let setup = Setup {
            cutoff_hz,
            wire_points,
            coupling,
        };
        modal::run(c, &setup).expect("modal")
    })
}

fn candidates() -> Vec<(&'static str, Runner)> {
    vec![
        (
            "1 모달+지연 외력 (20k, 64점)",
            modal_runner(Coupling::Delayed, 20_000.0, 64),
        ),
        (
            "2 모달+물리 공간 충돌 (20k, 64점)",
            modal_runner(Coupling::Implicit, 20_000.0, 64),
        ),
        (
            "2' 축소판 (8k, 32점)",
            modal_runner(Coupling::Implicit, 8_000.0, 32),
        ),
        ("3 FDTD", Box::new(fdtd::run)),
    ]
}

/// 사전 등록한 안정성 합격선 (experiments/log.md). 초기 에너지 대비 값이다.
const MAX_DRIFT: f64 = 1e-9;
const MAX_STEP_INCREASE: f64 = 1e-11;
/// 사전 등록한 판정 조건
const SPEEDS: [f64; 4] = [1.0, 5.0, 15.0, 30.0];
const STIFFNESS_SCALES: [f64; 2] = [1.0, 100.0];
const JUDGE_SECONDS: f64 = 0.5;

struct Verdict {
    label: String,
    free: Outcome,
    lossy: Outcome,
}

impl Verdict {
    fn diverged(&self) -> bool {
        self.free.diverged || self.lossy.diverged
    }
    fn passes(&self) -> bool {
        !self.diverged()
            && self.free.energy_drift < MAX_DRIFT
            && self.lossy.max_step_increase < MAX_STEP_INCREASE
    }
    fn name(&self) -> &'static str {
        match (self.passes(), self.diverged()) {
            (true, _) => "합격",
            (_, true) => "발산",
            _ => "불합격",
        }
    }
}

fn judge(run: &Runner, speeds: &[f64], seconds: f64) -> Vec<Verdict> {
    let mut out = Vec::new();
    for &speed in speeds {
        for wire_stiffness_scale in STIFFNESS_SCALES {
            let case = Case {
                seconds,
                speed,
                wire_stiffness_scale,
                record_energy: true,
                ..Case::base()
            };
            out.push(Verdict {
                label: format!("{speed} | x{wire_stiffness_scale}"),
                free: run(&Case {
                    damping: false,
                    ..case
                }),
                lossy: run(&case),
            });
        }
    }
    out
}

fn stability() {
    let seconds = if std::env::args().any(|a| a == "--short") {
        0.05
    } else {
        JUDGE_SECONDS
    };
    println!("## 안정성 ({seconds} s, 96 kHz)");
    println!("후보 | 속도 | 강성 | 무감쇠 드리프트 | 감쇠 스텝 증가 | 접촉 수 | 최대 와이어힘 N | 미수렴 | 판정");
    for (name, run) in candidates() {
        for v in judge(&run, &SPEEDS, seconds) {
            println!(
                "{name} | {} | {:.2e} | {:.2e} | {} | {:.2} | {} | {}",
                v.label,
                v.free.energy_drift,
                v.lossy.max_step_increase,
                v.lossy.wire_contacts,
                v.lossy.peak_wire_force,
                v.free.unconverged_steps + v.lossy.unconverged_steps,
                v.name()
            );
        }
    }
}

/// 등록한 속도 조건(96 kHz, 와이어 있음, 단일 스레드)에만 합격/불합격을 붙인다.
fn speed_label(case: &Case, total: f64) -> &'static str {
    let registered = case.fs == 96_000.0 && case.wire;
    match (registered, total <= 2.0) {
        (true, true) => "합격",
        (true, false) => "불합격",
        (false, true) => "등록 조건 아님(2 s 이내)",
        (false, false) => "등록 조건 아님(2 s 초과)",
    }
}

fn timing(name: &str, case: &Case, run: &dyn Fn(&Case) -> Outcome) {
    let t = Instant::now();
    let mut info = Outcome::default();
    for hit in 0..9 {
        info = run(&Case {
            speed: 1.0 + f64::from(hit),
            ..*case
        });
    }
    let total = t.elapsed().as_secs_f64();
    println!(
        "{name} @ {} kHz | 자유도 {} | 접촉점 {} | 9타 합계 {total:.2} s | {}",
        case.fs / 1000.0,
        info.nodes,
        info.contact_points,
        speed_label(case, total)
    );
}

fn speed() {
    println!("\n## 속도 (9타 x 0.5 s, 단일 스레드)");
    for fs in [96_000.0, 48_000.0] {
        for (name, run) in candidates() {
            timing(name, &Case { fs, ..Case::base() }, &*run);
        }
    }
    println!("\n## 속도의 접촉점 수 의존 (후보 2, 20k, 96 kHz)");
    for points in [16, 32, 64, 128] {
        timing(
            &format!("{points}점"),
            &Case::base(),
            &*modal_runner(Coupling::Implicit, 20_000.0, points),
        );
    }
}

fn compare() {
    println!("\n## 와이어 유무 (5 m/s, 96 kHz)");
    let dir = std::path::Path::new("target/out");
    std::fs::create_dir_all(dir).expect("target/out");
    for (label, run) in [
        ("modal2", modal_runner(Coupling::Implicit, 20_000.0, 64)),
        ("fdtd3", Box::new(fdtd::run) as Runner),
    ] {
        for wire in [false, true] {
            let c = Case {
                wire,
                ..Case::base()
            };
            let p = run(&c).pressure;
            let d = diagnose(&p, c.fs as u32).expect("diagnose");
            println!(
                "{label} wire={wire} | 피크 {:.1} Pa | 센트로이드 {:.0} Hz | f01 {:.1} Hz",
                d.peak, d.spectral_centroid_hz, d.f01_hz
            );
            // 들어보기용: 2:1 솎기(단순 평균), -3 dBFS 정규화. 물리 출력이 아니다.
            let path = dir.join(format!(
                "g05_{label}_{}.wav",
                if wire { "wire" } else { "nowire" }
            ));
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut w = hound::WavWriter::create(path, spec).expect("wav");
            for pair in p.as_chunks::<2>().0 {
                let v = (0.5 * (pair[0] + pair[1]) / d.peak * 0.7 * 32767.0).round() as i16;
                w.write_sample(v).expect("wav");
                w.write_sample(v).expect("wav");
            }
            w.finalize().expect("wav");
        }
    }
}

/// 독립 타격 9개를 스레드로 동시에 돌린 보조 측정(5.3절이 허용하는 작업 단위 병렬).
fn threaded() {
    println!("\n## 보조: 9타를 스레드 9개로 (단일 솔버 내부는 그대로 순차)");
    for fs in [96_000.0, 48_000.0] {
        let t = Instant::now();
        std::thread::scope(|scope| {
            for hit in 0..9 {
                scope.spawn(move || {
                    fdtd::run(&Case {
                        fs,
                        speed: 1.0 + f64::from(hit),
                        ..Case::base()
                    })
                });
            }
        });
        println!(
            "3 FDTD @ {} kHz | 9타 합계 {:.2} s",
            fs / 1000.0,
            t.elapsed().as_secs_f64()
        );
    }
}

/// G1 첫 작업(experiments/log.md): 20줄, 48 kHz, 9타를 스레드 9개로. 합격선 2 s.
const G1_REPEATS: usize = 5;

fn g1_case() -> Case {
    Case {
        wires: 20,
        fs: 48_000.0,
        ..Case::base()
    }
}

/// 9타를 스레드 하나에 하나씩 돌린 벽시계 시간과 와이어 접촉 수
fn nine_hits_threaded(case: Case) -> (f64, usize, Outcome) {
    let t = Instant::now();
    let outs: Vec<Outcome> = std::thread::scope(|scope| {
        let hs: Vec<_> = (0..9)
            .map(|hit| {
                scope.spawn(move || {
                    fdtd::run(&Case {
                        speed: 1.0 + f64::from(hit),
                        ..case
                    })
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().expect("thread")).collect()
    });
    let secs = t.elapsed().as_secs_f64();
    let contacts = outs.iter().map(|o| o.wire_contacts).sum();
    (secs, contacts, outs.into_iter().next().expect("9타"))
}

fn g1_first_task() {
    println!("## G1 첫 작업: 와이어 20줄, 48 kHz, 9스레드, 9타 x 0.5 s (합격선 2 s)");
    let mut all = true;
    for r in 1..=G1_REPEATS {
        let (secs, contacts, o) = nine_hits_threaded(g1_case());
        all &= secs <= 2.0;
        println!(
            "{r}회 | {secs:.2} s | 막 노드 {} | 접촉점 {} | 접촉 {contacts} | {}",
            o.nodes,
            o.contact_points,
            if secs <= 2.0 {
                "2 s 이내"
            } else {
                "2 s 초과"
            }
        );
    }
    let t = Instant::now();
    for hit in 0..9 {
        fdtd::run(&Case {
            speed: 1.0 + f64::from(hit),
            ..g1_case()
        });
    }
    println!(
        "단일 스레드 9타 합계(참고) {:.2} s",
        t.elapsed().as_secs_f64()
    );
    println!("속도 판정: {}", if all { "합격" } else { "불합격" });
}

/// G1 예압 실험(experiments/log.md에 사전 등록): 되튐이 줄어드는지 잰다.
fn g1_preload() {
    println!("## G1 예압 (20줄, 48 kHz, 5 m/s)");
    println!("T | d mm | 타격 피크(0-3 ms) | 되튐 피크(5-20 ms) | 무타격 피크(0.05 s) | 무감쇠 드리프트 | 감쇠 스텝 증가 | 2-10k ON/OFF dB(0-30ms) | 판정");
    for tension in [5.0, 20.0] {
        for d_mm in [0.0, 0.1, 0.3, 0.5, 1.0, 2.0] {
            let base = Case {
                fs: 48_000.0,
                wires: 20,
                wire_tension: tension,
                preload_m: d_mm * 1e-3,
                ..Case::base()
            };
            let hit = fdtd::run(&base);
            let window = |o: &Outcome, a: usize, b: usize| {
                o.pressure[a * 48..b * 48]
                    .iter()
                    .fold(0.0f64, |m, v| m.max(v.abs()))
            };
            let (strike, slap) = (window(&hit, 0, 3), window(&hit, 5, 20));
            let quiet = fdtd::run(&Case {
                speed: 0.0,
                seconds: 0.05,
                ..base
            });
            let silence = quiet.pressure.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let short = Case {
                seconds: 0.1,
                record_energy: true,
                ..base
            };
            let free = fdtd::run(&Case {
                damping: false,
                ..short
            });
            let lossy = fdtd::run(&short);
            let off = fdtd::run(&Case {
                wire: false,
                ..base
            });
            let high = |o: &Outcome| band_energy(&o.pressure[..1440], 48_000.0, 2_000.0, 10_000.0);
            let gain = 10.0 * ignd_core::math::log10(high(&hit) / high(&off));
            let stable = !free.diverged
                && !lossy.diverged
                && free.energy_drift < MAX_DRIFT
                && lossy.max_step_increase < MAX_STEP_INCREASE;
            let ok = slap <= strike && silence <= 0.1 && stable;
            println!(
                "{tension} | {d_mm} | {strike:.1} | {slap:.1} | {silence:.4} | {:.2e} | {:.2e} | {gain:+.1} | {}",
                free.energy_drift, lossy.max_step_increase,
                if ok { "성공" } else { "실패" }
            );
        }
    }
}

/// [lo, hi) Hz 대역의 에너지(짧은 구간용, Hann 창)
fn band_energy(x: &[f64], fs: f64, lo: f64, hi: f64) -> f64 {
    let n = x.len().next_power_of_two();
    let mut re = vec![0.0; n];
    let m = (x.len() - 1) as f64;
    for (i, v) in x.iter().enumerate() {
        let c = ignd_core::math::cos(2.0 * ignd_core::math::PI * i as f64 / m);
        re[i] = v * (0.5 - 0.5 * c);
    }
    let mut im = vec![0.0; n];
    ignd_core::analysis::fft(&mut re, &mut im);
    let mut e = 0.0;
    for k in 1..n / 2 {
        let f = k as f64 * fs / n as f64;
        if f >= lo && f < hi {
            e += re[k] * re[k] + im[k] * im[k];
        }
    }
    e
}

/// 와이어 없이 두 솔버를 격자·차단 주파수로 정제하며 서로 맞는지 본다.
fn cross() {
    println!("## 교차 검증 (와이어 없음, 5 m/s)");
    let c = |fs| Case {
        wire: false,
        fs,
        ..Case::base()
    };
    let show = |label: String, o: &Outcome, fs: f64| {
        let d = diagnose(&o.pressure, fs as u32).expect("diagnose");
        println!(
            "{label} | 피크 {:.2} Pa | 센트로이드 {:.1} Hz | f01 {:.2} Hz | {:?}",
            d.peak,
            d.spectral_centroid_hz,
            d.f01_hz,
            d.mode_peaks
                .iter()
                .take(4)
                .map(|p| (p.hz.round(), p.level_db.round()))
                .collect::<Vec<_>>()
        );
    };
    for (fs, cut) in [(96e3, 10e3), (96e3, 20e3), (192e3, 20e3), (192e3, 40e3)] {
        let o = modal_runner(Coupling::Implicit, cut, 2)(&c(fs));
        show(format!("modal {}k cut {}k", fs / 1e3, cut / 1e3), &o, fs);
    }
    for fs in [48e3, 96e3, 192e3] {
        show(format!("fdtd {}k", fs / 1e3), &fdtd::run(&c(fs)), fs);
    }
}

/// 와이어 한 줄의 추가 비용(20줄 외삽용).
fn wire_cost() {
    for fs in [96_000.0, 48_000.0] {
        for wire in [false, true] {
            let case = Case {
                wire,
                fs,
                ..Case::base()
            };
            timing(&format!("3 FDTD wire={wire}"), &case, &fdtd::run);
        }
    }
}

fn main() {
    if std::env::args().any(|a| a == "--g1-preload") {
        g1_preload();
        return;
    }
    if std::env::args().any(|a| a == "--g1-wires20") {
        g1_first_task();
        return;
    }
    if std::env::args().any(|a| a == "--wirecost") {
        wire_cost();
        return;
    }
    if std::env::args().any(|a| a == "--cross") {
        cross();
        return;
    }
    if std::env::args().any(|a| a == "--threads") {
        threaded();
        return;
    }
    if std::env::args().any(|a| a == "--speed") {
        speed();
        return;
    }
    stability();
    speed();
    compare();
}

#[cfg(test)]
mod tests {
    //! 빠른 테스트는 0.02 s·속도 2종만 본다. 사전 등록한 전체 판정(0.5 s, 속도 4종 × 강성 2종)은
    //! 오래 걸려서 `#[ignore]`이며 이렇게 다시 돌린다:
    //! `cargo test --release -p ignd-cli --example g05_spike -- --ignored --nocapture`
    use super::*;

    fn assert_all_pass(run: &Runner, speeds: &[f64], seconds: f64) {
        let verdicts = judge(run, speeds, seconds);
        assert_eq!(verdicts.len(), speeds.len() * STIFFNESS_SCALES.len());
        for v in &verdicts {
            println!(
                "{} | 드리프트 {:.2e} | 스텝 증가 {:.2e} | 와이어 접촉 {} | {}",
                v.label,
                v.free.energy_drift,
                v.lossy.max_step_increase,
                v.lossy.wire_contacts,
                v.name()
            );
        }
        for v in &verdicts {
            assert!(v.passes(), "{}: {}", v.label, v.name());
            // 와이어가 닿지 않았다면 충돌 안정성을 본 것이 아니다.
            assert!(
                v.free.wire_contacts > 0 && v.lossy.wire_contacts > 0,
                "{}",
                v.label
            );
        }
    }

    fn fdtd_runner() -> Runner {
        Box::new(fdtd::run)
    }

    /// 접촉 풀이를 60자리 십진 연산으로 구한 참값과 대조한다 (강성, 유연도, e, s_free, 힘).
    #[test]
    fn solve_matches_high_precision_reference() {
        let refs: &[(f64, f64, f64, f64, f64)] = &[
            (100000000.0, 3e-05, -0.0001, 0.0003, 4.960315904657541),
            (100000000.0, 3e-05, 0.0, 1e-06, 0.015565972471895307),
            (100000000.0, 3e-05, 0.0, 0.0003, 8.786475490086048),
            (100000000.0, 3e-05, 1e-08, 1e-06, 0.015883598222550425),
            (100000000.0, 3e-05, 1e-08, 0.0003, 8.786984251653882),
            (100000000.0, 3e-05, 1e-08, -2e-05, 1.9999999400000037e-08),
            (100000000.0, 3e-05, 3e-05, 1e-06, 2.580442879178159),
            (100000000.0, 3e-05, 3e-05, 0.0003, 10.529374285672791),
            (100000000.0, 3e-05, 3e-05, -2e-05, 2.2519677712138924),
            (100000000.0, 3e-05, 0.001, 1e-06, 205.35468655912635),
            (100000000.0, 3e-05, 0.001, 0.0003, 210.39888542925056),
            (100000000.0, 3e-05, 0.001, -2e-05, 205.00495643915283),
            (1000000.0, 3e-05, -0.0001, 0.0003, 0.6283668629048009),
            (1000000.0, 3e-05, 0.0, 1e-06, 0.0003929478253599041),
            (1000000.0, 3e-05, 0.0, 0.0003, 1.6001169699275797),
            (1000000.0, 3e-05, 1e-08, 1e-06, 0.0004027827901243181),
            (1000000.0, 3e-05, 1e-08, 0.0003, 1.6002404379303117),
            (1000000.0, 3e-05, 1e-08, -2e-05, 1.9999999994e-10),
            (1000000.0, 3e-05, 3e-05, 1e-06, 0.15019926478418377),
            (1000000.0, 3e-05, 3e-05, 0.0003, 1.9909907272890923),
            (1000000.0, 3e-05, 3e-05, -2e-05, 0.08477348419188133),
            (1000000.0, 3e-05, 0.001, 1e-06, 19.333820215635434),
            (1000000.0, 3e-05, 0.001, 0.0003, 23.004829005773203),
            (1000000.0, 3e-05, 0.001, -2e-05, 19.08484621976791),
            (100000000.0, 1e-06, -0.0001, 0.0003, 46.22151226491507),
            (100000000.0, 1e-06, 0.0, 1e-06, 0.03775615037857184),
            (100000000.0, 1e-06, 0.0, 0.0003, 107.13617740517213),
            (100000000.0, 1e-06, 1e-08, 1e-06, 0.038688972404598496),
            (100000000.0, 1e-06, 1e-08, 0.0003, 107.14375294049847),
            (100000000.0, 1e-06, 1e-08, -2e-05, 1.999999998e-08),
            (100000000.0, 1e-06, 3e-05, 1e-06, 12.15000398268122),
            (100000000.0, 1e-06, 3e-05, 0.0003, 131.02966751960244),
            (100000000.0, 1e-06, 3e-05, -2e-05, 7.2240107122154065),
            (100000000.0, 1e-06, 0.001, 1e-06, 1125.182761523156),
            (100000000.0, 1e-06, 0.001, 0.0003, 1284.6250428687897),
            (100000000.0, 1e-06, 0.001, -2e-05, 1114.7271064873255),
        ];
        for &(k, g, e, s_free, want) in refs {
            let got = common::Law(k).solve(e, s_free, g);
            assert!(
                (got - want).abs() <= 1e-12 * want,
                "k={k} g={g} e={e} s_free={s_free}: {got} vs {want}"
            );
        }
    }

    #[test]
    fn implicit_modal_is_stable() {
        assert_all_pass(
            &modal_runner(Coupling::Implicit, 8_000.0, 32),
            &[1.0, 30.0],
            0.02,
        );
    }

    #[test]
    fn fdtd_is_stable() {
        assert_all_pass(&fdtd_runner(), &[1.0, 30.0], 0.02);
    }

    #[test]
    #[ignore = "사전 등록한 0.5 s 전체 판정, --release로 실행"]
    fn judge_0_5s_fdtd() {
        assert_all_pass(&fdtd_runner(), &SPEEDS, JUDGE_SECONDS);
    }

    #[test]
    #[ignore = "사전 등록한 0.5 s 전체 판정, --release로 실행"]
    fn judge_0_5s_implicit_modal() {
        assert_all_pass(
            &modal_runner(Coupling::Implicit, 20_000.0, 64),
            &SPEEDS,
            JUDGE_SECONDS,
        );
    }

    #[test]
    #[ignore = "사전 등록한 0.5 s 전체 판정, --release로 실행"]
    fn judge_0_5s_implicit_modal_reduced() {
        assert_all_pass(
            &modal_runner(Coupling::Implicit, 8_000.0, 32),
            &SPEEDS,
            JUDGE_SECONDS,
        );
    }

    /// 예압은 정적 평형에서 시작해야 한다: 스틱 없이 소리가 나면 시작이 클릭이라는 뜻이다.
    #[test]
    fn preload_starts_at_rest_and_stays_stable() {
        let quiet = Case {
            fs: 48_000.0,
            wires: 20,
            preload_m: 1e-3,
            seconds: 0.02,
            speed: 0.0,
            ..Case::base()
        };
        let peak = |o: &Outcome| o.pressure.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let o = fdtd::run(&quiet);
        assert!(peak(&o) < 1e-6, "{}", peak(&o));
        // 예압이 없는 것과 달라야 한다: 실제로 막이 눌려 있다.
        let hit = fdtd::run(&Case {
            speed: 5.0,
            record_energy: true,
            ..quiet
        });
        let plain = fdtd::run(&Case {
            preload_m: 0.0,
            speed: 5.0,
            ..quiet
        });
        assert!((peak(&hit) / peak(&plain) - 1.0).abs() > 1e-3);
        assert!(!hit.diverged && hit.max_step_increase < MAX_STEP_INCREASE);
        let free = fdtd::run(&Case {
            damping: false,
            speed: 5.0,
            record_energy: true,
            ..quiet
        });
        assert!(free.energy_drift < MAX_DRIFT, "{}", free.energy_drift);
    }

    #[test]
    #[ignore = "G1 첫 작업의 20줄·48 kHz 안정성 판정, --release로 실행"]
    fn judge_0_5s_fdtd_20_wires_48k() {
        let run: Runner = Box::new(|c| {
            fdtd::run(&Case {
                wires: 20,
                fs: 48_000.0,
                ..*c
            })
        });
        assert_all_pass(&run, &SPEEDS, JUDGE_SECONDS);
    }

    /// 후보 1의 탈락 기록: 8건 모두 불합격이다.
    #[test]
    #[ignore = "사전 등록한 0.5 s 전체 판정, --release로 실행"]
    fn judge_0_5s_delayed_force_fails_as_recorded() {
        let verdicts = judge(
            &modal_runner(Coupling::Delayed, 20_000.0, 64),
            &SPEEDS,
            JUDGE_SECONDS,
        );
        // 발산 개수(처음 6건, 풀이를 바꾼 뒤 7건)는 반올림에 민감해 고정하지 않는다.
        // 무너지지 않아야 하는 것은 "8건 모두 불합격, 강성 ×100은 모두 발산"이다.
        assert_eq!(verdicts.len(), 8);
        for v in &verdicts {
            assert!(!v.passes(), "{}", v.label);
            assert!(v.diverged() || !v.label.ends_with("x100"), "{}", v.label);
        }
    }
}
