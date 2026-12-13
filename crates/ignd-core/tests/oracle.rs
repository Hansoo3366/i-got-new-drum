//! 해석해 오라클과 물리 성질 테스트.
// 테스트의 기준값 계산은 엔진의 libm 래퍼와 일부러 독립시킨다.
#![allow(clippy::disallowed_methods)]

use ignd_core::analysis::{diagnose, fft, Diagnosis};
use ignd_core::bessel::zeros_up_to;
use ignd_core::contact;
use ignd_core::membrane::{analytic_f01_hz, modes};
use ignd_core::radiation::{axial_fir, AIR_DENSITY, SOUND_SPEED};
use ignd_core::render::{render, render_surface_velocity, Rendered, SolverConfig};
use ignd_core::spec::{Spec, SAMPLE_RATE_HZ};
use std::f64::consts::PI;

const EXAMPLE: &str = include_str!("../../../examples/membrane_14in_single.json");

fn example() -> Spec {
    let mut s = Spec::from_json(EXAMPLE).unwrap();
    s.render.duration_s = 1.0;
    s
}

fn run(s: &Spec) -> Rendered {
    render(s, &SolverConfig::default()).unwrap()
}

fn measure(s: &Spec) -> Diagnosis {
    diagnose(&run(s).pressure_pa, SAMPLE_RATE_HZ).unwrap()
}

fn rel(a: f64, b: f64) -> f64 {
    (a / b - 1.0).abs()
}

/// 목표 주파수에 가장 가까운 피크
fn nearest(d: &Diagnosis, hz: f64) -> f64 {
    d.mode_peaks
        .iter()
        .map(|p| p.hz)
        .min_by(|a, b| (a - hz).abs().total_cmp(&(b - hz).abs()))
        .unwrap()
}

fn peak_level_db(d: &Diagnosis, hz: f64) -> Option<f64> {
    d.mode_peaks
        .iter()
        .find(|p| rel(p.hz, hz) < 0.01)
        .map(|p| p.level_db)
}

// --- 모드 ---

#[test]
fn bessel_zeros_match_published_values() {
    // Abramowitz & Stegun 표 9.5
    let table: [(i32, [f64; 3]); 4] = [
        (0, [2.404825557695773, 5.520078110286311, 8.653727912911013]),
        (1, [3.831705970207512, 7.015586669815619, 10.17346813506272]),
        (2, [5.135622301840683, 8.417244140399864, 11.61984117214906]),
        (5, [8.771483815959954, 12.33860419746689, 15.70017407971167]),
    ];
    for (m, expected) in table {
        let z = zeros_up_to(m, 16.0);
        for (got, want) in z.iter().zip(expected) {
            assert!(rel(*got, want) < 1e-12, "J_{m}: {got} vs {want}");
        }
    }
}

#[test]
fn no_mode_is_missed_below_cutoff() {
    // 높은 차수까지 맥마흔 점근식과 대조해 영점을 건너뛰지 않았는지 본다.
    for m in [0, 1, 10, 40] {
        let z = zeros_up_to(m, 240.0);
        let k = z.len() as f64;
        let beta = (k + 0.5 * f64::from(m) - 0.25) * PI;
        let mu = 4.0 * f64::from(m) * f64::from(m);
        let asymptotic = beta
            - (mu - 1.0) / (8.0 * beta)
            - 4.0 * (mu - 1.0) * (7.0 * mu - 31.0)
                / (3.0 * (8.0 * beta) * (8.0 * beta) * (8.0 * beta));
        let last = *z.last().unwrap();
        assert!(
            (last - asymptotic).abs() < 1.0,
            "J_{m}: {last} vs {asymptotic}"
        );
        for w in z.windows(2) {
            assert!(w[1] - w[0] > 3.0);
        }
    }
}

#[test]
fn model_f01_and_ratios_match_analytic() {
    let s = example();
    let all = modes(&s.instrument, 3000.0);
    let find = |m: i32, n: usize| {
        all.iter()
            .find(|k| k.m == m && k.n == n)
            .unwrap()
            .frequency_hz()
    };
    let f01 = find(0, 1);
    assert!(rel(f01, analytic_f01_hz(&s.instrument)) < 1e-12);
    // 기획서 5.1절의 표기는 1.594, 2.136, 2.296이지만, A&S 영점의 비는 1.59334, 2.13555,
    // 2.29542라서 첫째와 셋째는 셋째 자리 반올림과도 맞지 않는다. 참값과 엄격하게 대조한다.
    let j01 = 2.404825557695773;
    for (m, n, zero) in [
        (1, 1, 3.831705970207512),
        (2, 1, 5.135622301840683),
        (0, 2, 5.520078110286311),
    ] {
        let got = find(m, n) / f01;
        assert!(rel(got, zero / j01) < 1e-12, "({m},{n}): {got}");
    }
}

#[test]
fn modal_mass_matches_numerical_integral() {
    // 모드 질량 σ∫φ²dS를 닫힌 형태(베셀 항등식) 대신 극좌표 중점 적분으로 확인한다.
    let i = example().instrument;
    for mode in modes(&i, 1500.0) {
        let (nr, nt) = (800, 400);
        let mut sum = 0.0;
        for a in 0..nr {
            let rho = (a as f64 + 0.5) / nr as f64;
            for b in 0..nt {
                let theta = 2.0 * PI * (b as f64 + 0.5) / nt as f64;
                let phi = mode.shape(rho, theta);
                sum += phi * phi * rho;
            }
        }
        let area_element = i.radius_m * i.radius_m / nr as f64 * 2.0 * PI / nt as f64;
        let want = i.area_density_kg_m2 * sum * area_element;
        assert!(
            rel(mode.mass, want) < 1e-4,
            "({},{}): {} vs {want}",
            mode.m,
            mode.n,
            mode.mass
        );
    }
}

#[test]
fn higher_modes_decay_faster() {
    let mut all = modes(&example().instrument, 20_000.0);
    all.sort_by(|a, b| a.omega.total_cmp(&b.omega));
    for w in all.windows(2) {
        assert!(w[1].gamma >= w[0].gamma);
    }
    assert!(all.last().unwrap().gamma > 10.0 * all[0].gamma);
}

// --- 렌더된 신호에서 잰 값 ---

#[test]
fn rendered_f01_matches_analytic() {
    for (r, t, d) in [
        (0.1778, 3000.0, 0.353),
        (0.1651, 4500.0, 0.26),
        (0.2032, 2000.0, 0.353),
    ] {
        let mut s = example();
        s.instrument.radius_m = r;
        s.instrument.tension_n_per_m = t;
        s.instrument.area_density_kg_m2 = d;
        let got = measure(&s).f01_hz;
        let want = analytic_f01_hz(&s.instrument);
        assert!(rel(got, want) < 0.001, "{got} vs {want}");
    }
}

#[test]
fn rendered_dry_has_axisymmetric_ratios() {
    let d = measure(&example());
    for zero in [5.520078110286311, 8.653727912911013] {
        let want = zero / 2.404825557695773;
        let got = nearest(&d, want * d.f01_hz) / d.f01_hz;
        assert!(rel(got, want) < 0.002, "{got} vs {want}");
    }
}

#[test]
fn dry_excludes_nonaxisymmetric_modes() {
    // 축상 Rayleigh 적분에서 m>0 모드는 0이어야 한다. 편심 타격으로 강하게 여기해도 같다.
    let mut s = example();
    s.strike.position_normalized = [0.5, 0.0];
    let d = measure(&s);
    for ratio in [1.594, 2.136] {
        assert_eq!(peak_level_db(&d, ratio * d.f01_hz), None);
    }
}

#[test]
fn surface_velocity_shows_all_low_mode_ratios() {
    // Dry에 없는 (1,1), (2,1)은 막 표면 속도에서 잰다. (0,2)는 중심에서 재야 한다:
    // 다른 위치에서는 이웃한 (2,1)보다 30 dB 이상 작아 스펙트럼 누설에 끌린다.
    let mut s = example();
    s.strike.position_normalized = [0.5, 0.0];
    let cfg = SolverConfig {
        mode_cutoff_hz: 3000.0,
        ..SolverConfig::default()
    };
    let f01 = analytic_f01_hz(&s.instrument);
    let j01 = 2.404825557695773;
    for (pickup, zeros) in [
        (0.5, vec![3.831705970207512, 5.135622301840683]),
        (0.0, vec![5.520078110286311]),
    ] {
        let v = render_surface_velocity(&s, &cfg, pickup, 0.3).unwrap();
        let d = diagnose(&v, SAMPLE_RATE_HZ).unwrap();
        let measured_f01 = nearest(&d, f01);
        assert!(rel(measured_f01, f01) < 0.0005, "f01 {measured_f01}");
        for zero in zeros {
            let want = zero / j01;
            let got = nearest(&d, want * f01) / measured_f01;
            assert!(rel(got, want) < 0.0005, "{got} vs {want}");
        }
    }
}

#[test]
fn frequency_scales_with_sqrt_tension() {
    let base = measure(&example()).f01_hz;
    for k in [0.5, 2.0, 4.0] {
        let mut s = example();
        s.instrument.tension_n_per_m *= k;
        let got = measure(&s).f01_hz / base;
        assert!(rel(got, f64::sqrt(k)) < 0.001, "k={k}: {got}");
    }
}

// --- 방사 ---

#[test]
fn uniform_piston_matches_closed_form() {
    // 균일 피스톤의 축상 음압은 닫힌 형태가 있다: p = ρc[v(t - z/c) - v(t - √(z²+R²)/c)]
    let (r, z) = (0.1778, 1.0);
    let dt = 1.0 / 192_000.0;
    let fir = axial_fir(r, z, dt, 128, |_| 1.0).unwrap();
    let t1 = z / SOUND_SPEED;
    let t2 = (z * z + r * r).sqrt() / SOUND_SPEED;
    for f in [100.0, 1000.0, 5000.0, 10_000.0] {
        let w = 2.0 * PI * f;
        for i in 0..50 {
            let n = 4000 + i;
            let mut p = 0.0;
            for (k, tap) in fir.taps.iter().enumerate() {
                let step = n - fir.delay - k;
                let (a, b) = (step as f64 * dt, (step + 1) as f64 * dt);
                p += tap * ((w * b).sin() - (w * a).sin()) / dt;
            }
            let t = n as f64 * dt;
            let want = AIR_DENSITY * SOUND_SPEED * ((w * (t - t1)).sin() - (w * (t - t2)).sin());
            let scale = AIR_DENSITY * SOUND_SPEED * 2.0 * (w * (t2 - t1) / 2.0).sin().abs();
            assert!(
                (p - want).abs() < 0.01 * scale,
                "f={f} i={i}: {p} vs {want}"
            );
        }
    }
}

// --- 접촉과 에너지 ---

#[test]
fn contact_conserves_energy_without_damping() {
    let s = example();
    let all = modes(&s.instrument, 20_000.0);
    for speed in [0.5, 3.5, 15.0] {
        let c = contact::simulate(
            &all,
            s.instrument.radius_m,
            0.1,
            speed,
            1.0 / 192_000.0,
            0.03,
            0.0,
        )
        .unwrap();
        assert!(c.peak_force_n > 0.0);
        assert!(
            (c.final_energy_rel - 1.0).abs() < 1e-9,
            "{}",
            c.final_energy_rel
        );
        assert!(
            c.max_energy_increase_rel < 1e-11,
            "{}",
            c.max_energy_increase_rel
        );
    }
}

#[test]
fn contact_energy_never_increases_with_damping() {
    let s = example();
    let all = modes(&s.instrument, 20_000.0);
    for speed in [0.5, 3.5, 15.0] {
        let c = contact::simulate(
            &all,
            s.instrument.radius_m,
            0.1,
            speed,
            1.0 / 192_000.0,
            0.03,
            1.0,
        )
        .unwrap();
        assert!(
            c.max_energy_increase_rel < 1e-11,
            "{}",
            c.max_energy_increase_rel
        );
        assert!(c.final_energy_rel < 1.0);
    }
}

// --- 게이트 기준: 위치·장력·강도 변화 ---

#[test]
fn harder_strike_is_louder_and_contact_is_harder() {
    let mut s = example();
    let mut last: Option<Rendered> = None;
    for speed in [0.5, 2.0, 8.0] {
        s.strike.speed_m_s = speed;
        let r = run(&s);
        if let Some(prev) = &last {
            assert!(r.stats.peak_pressure_pa > prev.stats.peak_pressure_pa);
            assert!(r.stats.contact_peak_force_n > prev.stats.contact_peak_force_n);
        }
        last = Some(r);
    }
}

#[test]
fn harder_strike_is_brighter() {
    let mut s = example();
    let mut last = 0.0;
    for speed in [0.5, 2.0, 8.0] {
        s.strike.speed_m_s = speed;
        let c = measure(&s).spectral_centroid_hz;
        assert!(c > last, "speed={speed}: {c} <= {last}");
        last = c;
    }
}

#[test]
fn strike_on_nodal_circle_suppresses_mode_02() {
    // r/R = j01/j02는 (0,2) 모드의 마디라서 그 모드가 여기되지 않는다.
    let mut s = example();
    s.strike.position_normalized = [2.404825557695773 / 5.520078110286311, 0.0];
    let d = measure(&s);
    let f02 = 5.520078110286311 / 2.404825557695773 * d.f01_hz;
    assert_eq!(peak_level_db(&d, f02), None);
    s.strike.position_normalized = [0.1, 0.0];
    let d = measure(&s);
    assert!(peak_level_db(&d, f02).unwrap() > -30.0);
}

// --- 수치 안정성과 입력 검증 ---

#[test]
fn no_nan_or_inf_across_extremes() {
    for (r, t, d) in [
        (0.05, 8000.0, 0.1),
        (0.1778, 3000.0, 0.353),
        (0.3, 4000.0, 0.3),
    ] {
        for pos in [0.0, 0.3, 0.9] {
            for speed in [0.1, 20.0] {
                let mut s = example();
                s.instrument.radius_m = r;
                s.instrument.tension_n_per_m = t;
                s.instrument.area_density_kg_m2 = d;
                s.strike.position_normalized = [pos, 0.0];
                s.strike.speed_m_s = speed;
                s.render.duration_s = 0.1;
                let x = run(&s).pressure_pa;
                assert!(x.iter().all(|v| v.is_finite()));
                assert!(x.iter().any(|v| *v != 0.0));
            }
        }
    }
}

#[test]
fn budget_guard_stops_instead_of_lowering_quality() {
    let mut s = example();
    s.instrument.tension_n_per_m = 100.0;
    let e = render(&s, &SolverConfig::default()).unwrap_err();
    assert!(e.contains("예산 초과"), "{e}");
}

#[test]
fn tip_average_matches_numerical_disc_average() {
    let i = example().instrument;
    let a = contact::TIP_CONTACT_RADIUS_M / i.radius_m;
    for mode in modes(&i, 6000.0).iter().step_by(97) {
        let (nr, nt, r0) = (60, 60, 0.4);
        let (mut num, mut den) = (0.0, 0.0);
        for p in 0..nr {
            let d = a * (p as f64 + 0.5) / nr as f64;
            for q in 0..nt {
                let th = 2.0 * PI * q as f64 / nt as f64;
                let (x, y) = (r0 + d * th.cos(), d * th.sin());
                num += d * mode.shape(x.hypot(y), y.atan2(x));
                den += d;
            }
        }
        let got = contact::tip_shape(mode, i.radius_m, r0);
        assert!((got - num / den).abs() < 1e-4, "({},{})", mode.m, mode.n);
    }
}

#[test]
fn metrics_converge_in_time_step_and_mode_cutoff() {
    let s = example();
    let run = |oversample, mode_cutoff_hz| {
        let cfg = SolverConfig {
            oversample,
            mode_cutoff_hz,
            ..SolverConfig::default()
        };
        diagnose(&render(&s, &cfg).unwrap().pressure_pa, SAMPLE_RATE_HZ).unwrap()
    };
    let base = run(4, 20_000.0);
    for (name, finer) in [("dt/2", run(8, 20_000.0)), ("cutoff×2", run(8, 40_000.0))] {
        assert!(
            rel(base.peak, finer.peak) < 0.02,
            "{name} peak {} vs {}",
            base.peak,
            finer.peak
        );
        assert!(
            rel(base.spectral_centroid_hz, finer.spectral_centroid_hz) < 0.02,
            "{name} centroid {} vs {}",
            base.spectral_centroid_hz,
            finer.spectral_centroid_hz
        );
    }
}

#[test]
fn unknown_or_unimplemented_spec_is_rejected() {
    let bad = [
        EXAMPLE.replace(
            "\"speed_m_s\": 3.5",
            "\"speed_m_s\": 3.5, \"stick\": \"wood_5a\"",
        ),
        EXAMPLE.replace("membrane.single", "membrane.snare"),
        EXAMPLE.replace("\"tension_n_per_m\": 3000.0", "\"tension_n_per_m\": -1.0"),
        EXAMPLE.replace("[0.1, 0.0]", "[1.0, 0.0]"),
        EXAMPLE.replace("48000", "44100"),
    ];
    for text in bad {
        assert!(Spec::from_json(&text).is_err());
    }
}

// --- 분석기 자체 검증 (합성 엔진과 독립된 신호) ---

#[test]
fn fft_matches_dft() {
    let n = 64;
    let x: Vec<f64> = (0..n)
        .map(|i| ((i * i * 7 + i) % 13) as f64 - 6.0)
        .collect();
    let (mut re, mut im) = (x.clone(), vec![0.0; n]);
    fft(&mut re, &mut im);
    for k in 0..n {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let th = -2.0 * PI * ((k * i) % n) as f64 / n as f64;
            a += v * th.cos();
            b += v * th.sin();
        }
        assert!((a - re[k]).abs() < 1e-9 && (b - im[k]).abs() < 1e-9);
    }
}

#[test]
fn diagnose_recovers_known_synthetic_signal() {
    let fs = 48_000.0;
    let parts: [(f64, f64, f64); 3] = [(211.3, 1.0, 8.0), (480.7, 0.5, 14.0), (3010.0, 0.2, 30.0)];
    let x: Vec<f64> = (0..48_000)
        .map(|i| {
            let t = i as f64 / fs;
            parts
                .iter()
                .map(|(f, a, g)| a * (-g * t).exp() * (2.0 * PI * f * t).sin())
                .sum()
        })
        .collect();
    let d = diagnose(&x, 48_000).unwrap();
    for (f, _, _) in parts {
        assert!(rel(nearest(&d, f), f) < 0.001);
    }
    assert!(rel(d.f01_hz, 211.3) < 0.001);
    // 다른 피크(누설로 생긴 가짜 피크)가 없어야 한다.
    assert_eq!(d.mode_peaks.len(), 3, "{:?}", d.mode_peaks);
}

#[test]
fn diagnose_measures_linear_ramp_attack() {
    // 피크까지 10 ms 선형 상승이면 10→90% 시간은 8 ms다.
    let x: Vec<f64> = (0..48_000)
        .map(|i| if i <= 480 { i as f64 / 480.0 } else { 0.0 })
        .collect();
    let d = diagnose(&x, 48_000).unwrap();
    assert!(
        (d.attack_rise_ms - 8.0).abs() < 0.05,
        "{}",
        d.attack_rise_ms
    );
}

#[test]
fn diagnose_centroid_of_pure_tone() {
    let x: Vec<f64> = (0..65_536)
        .map(|i| (2.0 * PI * 1500.0 * i as f64 / 48_000.0).sin())
        .collect();
    let d = diagnose(&x, 48_000).unwrap();
    assert!(rel(d.spectral_centroid_hz, 1500.0) < 0.001);
}

#[test]
fn diagnose_rejects_nan_and_silence() {
    assert!(diagnose(&[0.0, f64::NAN], 48_000).is_err());
    assert!(diagnose(&[0.0; 100], 48_000).is_err());
}
