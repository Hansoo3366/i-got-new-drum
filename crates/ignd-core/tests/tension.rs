//! G3-1: 8러그 비균일 장력(SN-03). 기준은 experiments/log.md "G3-1"에 구현 전에 등록했다.
use ignd_core::math::{cos, jn, sin, sqrt, PI};
use ignd_core::performance::{perform, Performance, Strike, Switch};
use ignd_core::snare::{simulate, simulate_with, tension_field, Head, Output, Params};
use ignd_core::tension::{boundary_tension, lug_mean};

const MAX_DRIFT: f64 = 1e-9;
const MAX_STEP_INCREASE: f64 = 1e-11;

fn head(lugs: &[f64; 8], density: f64) -> Head {
    Head {
        tension_n_per_m: lug_mean(lugs),
        area_density_kg_m2: density,
    }
}

/// 비균일 러그(최대/최소 1.5): 윗막, 아랫막(돌려 놓음)
const BATTER_LUGS: [f64; 8] = [
    2800.0, 3400.0, 4200.0, 3600.0, 3000.0, 2900.0, 3100.0, 3000.0,
];
const RESONANT_LUGS: [f64; 8] = [
    3000.0, 3100.0, 2900.0, 2800.0, 4200.0, 3500.0, 3300.0, 3000.0,
];

fn lugged(p: Params) -> Params {
    Params {
        batter: head(&BATTER_LUGS, p.batter.area_density_kg_m2),
        resonant: head(&RESONANT_LUGS, p.resonant.area_density_kg_m2),
        batter_lugs: Some(BATTER_LUGS),
        resonant_lugs: Some(RESONANT_LUGS),
        ..p
    }
}

fn max_abs(x: &[f64]) -> f64 {
    x.iter().fold(0.0f64, |m, v| m.max(v.abs()))
}

fn score_one() -> Performance {
    Performance {
        strikes: vec![Strike {
            time_s: 0.0,
            position: [0.0, 0.3],
            speed_m_s: 5.0,
        }],
        ..Performance::default()
    }
}

/// 시험 1(b): 러그 8개가 모두 기준 장력이면 균일 장력과 Dry 압력이 1e-9·max|p| 안에서 같다(한 타 솔버, 연주 엔진).
#[test]
fn uniform_lugs_match_the_uniform_tension() {
    let base = Params {
        strainer_on: false,
        seconds: 0.02,
        ..Params::default()
    };
    let lugs = Params {
        batter_lugs: Some([base.batter.tension_n_per_m; 8]),
        resonant_lugs: Some([base.resonant.tension_n_per_m; 8]),
        ..base
    };
    let (a, b) = (simulate(&base).unwrap(), simulate(&lugs).unwrap());
    let (c, d) = (
        perform(&base, &score_one()).unwrap(),
        perform(&lugs, &score_one()).unwrap(),
    );
    for (x, y) in [(&a.pressure, &b.pressure), (&c.pressure, &d.pressure)] {
        assert_eq!(x.len(), y.len());
        let peak = max_abs(x);
        let diff = x
            .iter()
            .zip(y)
            .fold(0.0f64, |m, (p, q)| m.max((p - q).abs()));
        assert!(peak > 0.0 && diff <= 1e-9 * peak, "{diff} {peak}");
    }
}

/// 연속 해: 같은 경계값의 포아송 적분 T(r, θ) = (1/2π)∫ (R² − r²)/(R² − 2Rr cos(θ − φ) + r²)·T_b(φ) dφ
fn poisson(lugs: &[f64; 8], radius: f64, x: f64, y: f64) -> f64 {
    let n = 36_000;
    let (r2, mut s) = (x * x + y * y, 0.0);
    for i in 0..n {
        let phi = 2.0 * PI * (i as f64 + 0.5) / n as f64;
        let (bx, by) = (radius * cos(phi), radius * sin(phi));
        let d2 = (bx - x) * (bx - x) + (by - y) * (by - y);
        s += (radius * radius - r2) / d2 * boundary_tension(lugs, phi);
    }
    s / n as f64
}

/// 시험 2: 러그 0을 20% 조이면 장력이 이웃 러그 쪽, 중앙, 반대편까지 오르고, 최대원리와 연속 해를 만족한다.
#[test]
fn one_lug_spreads_stress_across_the_head() {
    let base = [3000.0; 8];
    let mut up = base;
    up[0] = 3600.0;
    let field = |lugs: &[f64; 8]| {
        let p = Params {
            batter: head(lugs, 0.353),
            batter_lugs: Some(*lugs),
            ..Params::default()
        };
        tension_field(&p, true).unwrap()
    };
    // 조인 쪽은 격자를 max(T)로 잡아 균일 쪽과 노드가 다르다. ΔT는 같은 격자에서 기저 3000을 뺀 값이다.
    let (f0, f1) = (field(&base), field(&up));
    // (a) 최대원리
    assert!(f1
        .iter()
        .all(|(_, _, t)| *t >= 3000.0 * (1.0 - 1e-9) && *t <= 3600.0 * (1.0 + 1e-9)));
    assert!(f0.iter().all(|(_, _, t)| *t == 3000.0));
    let radius = Params::default().radius_m;
    let at = |r: f64, deg: f64| {
        let (x, y) = (r * cos(deg * PI / 180.0), r * sin(deg * PI / 180.0));
        let i = f1
            .iter()
            .enumerate()
            .min_by(|a, b| {
                let (ax, ay, bx, by) = (a.1 .0 - x, a.1 .1 - y, b.1 .0 - x, b.1 .1 - y);
                let (da, db) = (ax * ax + ay * ay, bx * bx + by * by);
                da.partial_cmp(&db).unwrap()
            })
            .unwrap()
            .0;
        (f1[i], f1[i].2 - 3000.0)
    };
    // (b) 연속 해와 |차| ≤ 0.02·ΔT
    for (r, deg) in [
        (0.0, 0.0),
        (0.5, 0.0),
        (0.5, 45.0),
        (0.5, 90.0),
        (0.5, 180.0),
    ] {
        let ((x, y, t), _) = at(r * radius, deg);
        let exact = poisson(&up, radius, x, y);
        eprintln!("G3 포아송 r {r} θ {deg}: 이산 {t} 연속 {exact}");
        assert!((t - exact).abs() <= 0.02 * 600.0, "{r} {deg}: {t} {exact}");
    }
    // (c) 전파: 이웃 러그 쪽 > 중앙 > 반대편 > 0
    let (adjacent, center, opposite) = (
        at(0.5 * radius, 45.0).1,
        at(0.0, 0.0).1,
        at(0.5 * radius, 180.0).1,
    );
    assert!(
        adjacent > center && center > opposite && opposite > 0.0,
        "{adjacent} {center} {opposite}"
    );
    eprintln!("G3 전파: 이웃 {adjacent} 중앙 {center} 반대편 {opposite}");
    // (d) 평균값 정리: 중심 ΔT = ΔT/8 = 75 N/m의 ±10%
    assert!((center - 75.0).abs() <= 7.5, "{center}");
}

/// 280–360 Hz의 Hann 창 DFT 크기(0.05 Hz 간격, 괴르첼)
fn band_spectrum(x: &[f64], fs: f64) -> Vec<(f64, f64)> {
    let n = x.len();
    let w: Vec<f64> = (0..n)
        .map(|i| x[i] * (0.5 - 0.5 * cos(2.0 * PI * i as f64 / (n - 1) as f64)))
        .collect();
    (0..=1600)
        .map(|i| {
            let f = 280.0 + 0.05 * i as f64;
            let c = 2.0 * cos(2.0 * PI * f / fs);
            let (mut s1, mut s2) = (0.0, 0.0);
            for v in &w {
                let s = v + c * s1 - s2;
                s2 = s1;
                s1 = s;
            }
            (f, sqrt((s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0)))
        })
        .collect()
}

/// 띠 최대에서 −20 dB(크기 0.1배) 안의 극대 진동수
fn peaks(spec: &[(f64, f64)]) -> Vec<f64> {
    let top = spec.iter().fold(0.0f64, |m, s| m.max(s.1));
    (1..spec.len() - 1)
        .filter(|&i| {
            spec[i].1 > spec[i - 1].1 && spec[i].1 >= spec[i + 1].1 && spec[i].1 >= 0.1 * top
        })
        .map(|i| spec[i].0)
        .collect()
}

/// 시험 3: (1,1) 축퇴 짝이 균일 장력에서는 한 봉우리, 러그 하나를 +50% 조이면 둘로 갈리고 그 간격이 1차 섭동
/// 예측의 ±30% 안이다. 조인 러그는 45°(러그 1)이고 타격·관측은 90°라 두 고유 방향(45°, 135°)을 같이 울린다.
#[test]
fn a_tight_lug_splits_the_degenerate_mode() {
    let run = |lugs: [f64; 8]| {
        let p = Params {
            batter: head(&lugs, 0.353),
            batter_lugs: Some(lugs),
            air: false,
            strainer_on: false,
            damping: false,
            seconds: 1.0,
            ..Params::default()
        };
        let o = simulate_with(&p, &[[0.0, 0.1, 0.02]]).unwrap();
        assert!(!o.diverged);
        (p, peaks(&band_spectrum(&o.probes[0], p.fs)))
    };
    let (_, uniform) = run([3000.0; 8]);
    assert_eq!(uniform.len(), 1, "{uniform:?}");
    let mut lugs = [3000.0; 8];
    lugs[1] = 4500.0;
    let (p, split) = run(lugs);
    assert_eq!(split.len(), 2, "{split:?}");
    let measured = split[1] - split[0];
    // 1차 섭동: δ = Σ δT|∇φ|² / Σ T0|∇φ|², φ = J1(j r/R)·cos(θ − 45°) 또는 sin(θ − 45°)
    let j11 = 3.831_705_970_207_512;
    let t0 = lug_mean(&lugs);
    let radius = p.radius_m;
    let (mut nc, mut ns, mut dc, mut ds) = (0.0, 0.0, 0.0, 0.0);
    for (x, y, t) in tension_field(&p, true).unwrap() {
        let r = sqrt(x * x + y * y);
        if r == 0.0 {
            continue;
        }
        let z = j11 * r / radius;
        let (j1, dj1) = (jn(1, z), 0.5 * (jn(0, z) - jn(2, z)));
        let (c, s) = ((x + y) / (r * sqrt(2.0)), (y - x) / (r * sqrt(2.0)));
        let radial = j11 / radius * dj1;
        let angular = j1 / r;
        let gc = radial * radial * c * c + angular * angular * s * s;
        let gs = radial * radial * s * s + angular * angular * c * c;
        nc += (t - t0) * gc;
        ns += (t - t0) * gs;
        dc += t0 * gc;
        ds += t0 * gs;
    }
    let f = 0.5 * (split[0] + split[1]);
    let predicted = (f * 0.5 * (nc / dc - ns / ds)).abs();
    eprintln!("G3 분리: 균일 {uniform:?} 러그 {split:?} 측정 {measured} 예측 {predicted}");
    assert!(
        (measured - predicted).abs() <= 0.3 * predicted,
        "measured {measured} Hz, predicted {predicted} Hz, peaks {split:?}"
    );
}

fn check_energy(o: &Output, damping: bool, tag: &str) {
    assert!(!o.diverged, "{tag}");
    if damping {
        assert!(
            o.max_step_increase < MAX_STEP_INCREASE,
            "{tag}: {}",
            o.max_step_increase
        );
    } else {
        assert!(o.energy_drift < MAX_DRIFT, "{tag}: {}", o.energy_drift);
    }
}

/// 시험 4(a): 한 타 솔버(기본 구성, 와이어 ON), 두 막 모두 비균일 러그
#[test]
fn lug_field_energy_one_hit_solver() {
    for speed_m_s in [1.0, 15.0] {
        for damping in [false, true] {
            let o = simulate(&lugged(Params {
                seconds: 0.02,
                speed_m_s,
                damping,
                record_energy: true,
                ..Params::default()
            }))
            .unwrap();
            assert!(o.wire_contacts > 0);
            check_energy(&o, damping, &format!("{speed_m_s} {damping}"));
        }
    }
}

/// 시험 4(b): 프리셋 꼴 3차원 공기(성긴 8층, 반 칸 질량)
#[test]
fn lug_field_energy_with_coarse_air() {
    for speed_m_s in [1.0, 15.0] {
        for damping in [false, true] {
            let o = simulate(&lugged(Params {
                fs: 96_000.0,
                seconds: 0.01,
                speed_m_s,
                damping,
                record_energy: true,
                air_volume: Some(ignd_core::air::AirVolume {
                    inside: true,
                    outside: true,
                    margin_m: 0.04,
                    absorbing: damping,
                    layers: Some(8),
                    graded: false,
                    wall_mass: true,
                }),
                ..Params::default()
            }))
            .unwrap();
            check_energy(&o, damping, &format!("{speed_m_s} {damping}"));
        }
    }
}

/// 시험 4(c): 연주 엔진(연타, 겹친 팁, 레버 풀기·걸기, 예압 0.2 mm로 정적 이완도 장력장을 쓴다)
#[test]
fn lug_field_energy_performance_engine() {
    let hit = |time_s: f64, position: [f64; 2], speed_m_s: f64| Strike {
        time_s,
        position,
        speed_m_s,
    };
    let score = Performance {
        strikes: vec![
            hit(0.0, [0.0, 0.3], 5.0),
            hit(0.02, [0.2, -0.1], 8.0),
            hit(0.07, [0.0, 0.3], 4.0),
            hit(0.0715, [0.005, 0.3], 4.0),
        ],
        switches: vec![
            Switch {
                time_s: 0.04,
                engaged: false,
            },
            Switch {
                time_s: 0.11,
                engaged: true,
            },
        ],
    };
    for damping in [false, true] {
        let o = perform(
            &lugged(Params {
                seconds: 0.18,
                wire_preload_m: 2.0e-4,
                damping,
                record_energy: true,
                ..Params::default()
            }),
            &score,
        )
        .unwrap();
        assert!(o.lever_work_j.abs() > 0.0);
        check_energy(&o, damping, &format!("{damping}"));
    }
}

/// 장력 변조와 함께는 거부하고, 격자는 max(T)로 잡혀 노드가 줄어든다(CFL).
#[test]
fn lug_field_rejects_tension_modulation_and_uses_the_largest_tension() {
    let p = lugged(Params {
        seconds: 0.001,
        ..Params::default()
    });
    assert!(simulate(&Params {
        tension_modulation: 4.9e5,
        tension_headroom: 2.0,
        ..p
    })
    .is_err());
    let uniform = simulate(&Params {
        batter: head(&BATTER_LUGS, 0.353),
        ..Params {
            seconds: 0.001,
            ..Params::default()
        }
    })
    .unwrap();
    let field = simulate(&p).unwrap();
    assert!(field.batter_nodes < uniform.batter_nodes);
}
