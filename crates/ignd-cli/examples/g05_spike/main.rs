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

    /// 후보 1의 탈락 기록: 8건 모두 불합격이고 그중 6건이 발산한다.
    #[test]
    #[ignore = "사전 등록한 0.5 s 전체 판정, --release로 실행"]
    fn judge_0_5s_delayed_force_fails_as_recorded() {
        let verdicts = judge(
            &modal_runner(Coupling::Delayed, 20_000.0, 64),
            &SPEEDS,
            JUDGE_SECONDS,
        );
        assert_eq!(verdicts.iter().filter(|v| v.passes()).count(), 0);
        assert_eq!(verdicts.iter().filter(|v| v.diverged()).count(), 6);
    }
}
