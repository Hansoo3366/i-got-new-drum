//! G1 두 막 + 공기 + 와이어 모델의 사전 등록 기준(experiments/log.md).
// 테스트의 기준값 계산은 엔진의 libm 래퍼와 일부러 독립시킨다.
#![allow(clippy::disallowed_methods)]

use ignd_core::analysis::diagnose;
use ignd_core::bessel::zeros_up_to;
use ignd_core::snare::{air_stiffness, simulate, Head, Params};
use std::f64::consts::PI;

const MAX_DRIFT: f64 = 1e-9;
const MAX_STEP_INCREASE: f64 = 1e-11;

fn check_energy(seconds: f64, speeds: &[f64]) {
    check_energy_of(Params::default(), seconds, speeds);
}

fn check_energy_of(base: Params, seconds: f64, speeds: &[f64]) {
    for &speed_m_s in speeds {
        for strainer_on in [false, true] {
            for damping in [false, true] {
                let p = Params {
                    seconds,
                    speed_m_s,
                    strainer_on,
                    damping,
                    record_energy: true,
                    ..base
                };
                let o = simulate(&p).unwrap();
                assert!(!o.diverged, "{speed_m_s} {strainer_on} {damping}");
                if damping {
                    assert!(
                        o.max_step_increase < MAX_STEP_INCREASE,
                        "{speed_m_s} on={strainer_on}: {}",
                        o.max_step_increase
                    );
                } else {
                    assert!(
                        o.energy_drift < MAX_DRIFT,
                        "{speed_m_s} on={strainer_on}: {}",
                        o.energy_drift
                    );
                }
                assert_eq!(o.wire_contacts > 0, strainer_on);
            }
        }
    }
}

#[test]
fn energy_is_conserved_short() {
    check_energy(0.02, &[1.0, 30.0]);
}

/// 스틱 굽힘(등록 기준 A1)도 같은 합격선을 지킨다.
#[test]
fn stick_bending_energy_is_conserved_short() {
    let base = Params {
        stick_mass_kg: 0.01325,
        stick_bending: true,
        ..Params::default()
    };
    check_energy_of(base, 0.02, &[1.0, 30.0]);
}

#[test]
#[ignore = "등록 기준 A1 전체(0.5 s), --release로 실행"]
fn stick_bending_energy_is_conserved_full() {
    let base = Params {
        stick_mass_kg: 0.01325,
        stick_bending: true,
        ..Params::default()
    };
    check_energy_of(base, 0.5, &[1.0, 5.0, 15.0, 30.0]);
}

/// 장력 변조(등록 기준 T0)도 같은 합격선을 지킨다.
fn preloaded() -> Params {
    Params {
        wire_preload_m: 1.0e-3,
        wire_gap_spread_m: 1.0e-4,
        wire_tension_spread: 0.2,
        ..Params::default()
    }
}

/// 등록 기준 W0: 예압·간격·장력 편차가 있어도 같은 합격선을 지킨다.
#[test]
fn wire_preload_energy_is_conserved_short() {
    for speed_m_s in [1.0, 30.0] {
        for damping in [false, true] {
            let o = simulate(&Params {
                seconds: 0.02,
                speed_m_s,
                damping,
                record_energy: true,
                ..preloaded()
            })
            .unwrap();
            assert!(!o.diverged);
            assert!(o.wire_contacts > 0);
            if damping {
                assert!(
                    o.max_step_increase < MAX_STEP_INCREASE,
                    "{speed_m_s}: {}",
                    o.max_step_increase
                );
            } else {
                assert!(
                    o.energy_drift < MAX_DRIFT,
                    "{speed_m_s}: {}",
                    o.energy_drift
                );
            }
        }
    }
}

/// 타격이 없으면 예압만으로는 소리가 나지 않는다(정적 평형에서 시작).
#[test]
fn wire_preload_alone_is_silent() {
    let o = simulate(&Params {
        seconds: 0.05,
        speed_m_s: 0.0,
        ..preloaded()
    })
    .unwrap();
    let peak = o.pressure.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    assert!(peak <= 0.1, "{peak}");
}

#[test]
fn tension_modulation_energy_is_conserved_short() {
    let base = Params {
        tension_modulation: 4.9e5,
        tension_headroom: 4.0,
        ..Params::default()
    };
    check_energy_of(base, 0.02, &[1.0, 30.0]);
}

#[test]
#[ignore = "등록 기준 T0 전체(0.5 s), --release로 실행"]
fn tension_modulation_energy_is_conserved_full() {
    let base = Params {
        tension_modulation: 4.9e5,
        tension_headroom: 4.0,
        ..Params::default()
    };
    check_energy_of(base, 0.5, &[1.0, 5.0, 15.0, 30.0]);
}

/// 장력 변조 진단값: 5 m/s에서 순간 장력이 T0보다 커지고 격자 여유(4배) 안이며 초과 스텝이 없다.
#[test]
fn tension_modulation_reports_a_rising_tension() {
    let o = simulate(&Params {
        tension_modulation: 4.9e5,
        tension_headroom: 4.0,
        strainer_on: false,
        seconds: 0.02,
        ..Params::default()
    })
    .unwrap();
    assert!(o.peak_tension_ratio > 1.05, "{}", o.peak_tension_ratio);
    assert!(o.peak_tension_ratio < 4.0);
    assert_eq!(o.tension_overrun, 0);
}

#[test]
fn stick_bending_changes_the_contact_force() {
    let a = simulate(&Params {
        seconds: 0.02,
        ..Params::default()
    })
    .unwrap();
    let b = simulate(&Params {
        seconds: 0.02,
        stick_bending: true,
        ..Params::default()
    })
    .unwrap();
    assert!(a.strike_force.iter().any(|f| *f > 0.0));
    assert!(a.strike_force != b.strike_force);
}

#[test]
#[ignore = "등록 기준 A 전체(0.5 s), --release로 실행"]
fn energy_is_conserved_full() {
    check_energy(0.5, &[1.0, 5.0, 15.0, 30.0]);
}

/// 축대칭 모드 (영점, 진동수, 모드 질량, ∫φdS)
fn axisymmetric(head: &Head, radius: f64, count: usize) -> Vec<(f64, f64, f64)> {
    let c = (head.tension_n_per_m / head.area_density_kg_m2).sqrt();
    zeros_up_to(0, 400.0)
        .into_iter()
        .take(count)
        .map(|z| {
            let w = z * c / radius;
            let j1 = ignd_core::math::jn(1, z);
            let mass = head.area_density_kg_m2 * PI * radius * radius * j1 * j1;
            (w, mass, 2.0 * PI * radius * radius * j1 / z)
        })
        .collect()
}

/// 공동으로 결합된 진동수: 1 + K·Σ a²/(m(ω_n² - ω²)) = 0 의 낮은 근들.
fn coupled_frequencies(p: &Params, want: usize) -> Vec<f64> {
    let k = air_stiffness(p);
    let b = axisymmetric(&p.batter, p.radius_m, 60);
    let r = axisymmetric(&p.resonant, p.radius_m, 60);
    let f = |w: f64| {
        let mut s = 1.0;
        for (wn, m, a) in b.iter().chain(&r) {
            s += k * a * a / (m * (wn * wn - w * w));
        }
        s
    };
    let mut poles: Vec<f64> = b.iter().chain(&r).map(|m| m.0).collect();
    poles.sort_by(f64::total_cmp);
    let mut roots = Vec::new();
    // 극점 사이마다 f가 -∞에서 +∞(또는 반대)로 단조 증가하므로 근이 하나씩 있다.
    let mut lo_bound = 1.0;
    for pole in poles {
        let (mut lo, mut hi) = (lo_bound * (1.0 + 1e-12), pole * (1.0 - 1e-12));
        if hi > lo && f(lo).signum() != f(hi).signum() {
            let s_lo = f(lo).signum();
            for _ in 0..200 {
                let mid = 0.5 * (lo + hi);
                if f(mid).signum() == s_lo {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            roots.push(0.5 * (lo + hi) / (2.0 * PI));
        }
        lo_bound = pole;
        if roots.len() >= want + 4 {
            break;
        }
    }
    roots
}

#[test]
fn coupled_frequencies_have_physical_limits() {
    // 공기를 없애면(K → 0) 결합 진동수는 독립 막의 진동수로 돌아가야 한다.
    let p = Params {
        depth_m: 1.0e6,
        ..Params::default()
    };
    let f = coupled_frequencies(&p, 2);
    let f01 = |h: &Head| {
        2.404825557695773 / (2.0 * PI * 0.1778) * (h.tension_n_per_m / h.area_density_kg_m2).sqrt()
    };
    assert!((f[0] / f01(&p.batter) - 1.0).abs() < 1e-3, "{f:?}");
}

#[test]
fn fdtd_matches_coupled_frequency_oracle() {
    // 와이어 OFF. 낮은 축대칭 진동수 3개를 모달 오라클과 비교한다(등록 기준 B, 1%).
    let p = Params {
        strainer_on: false,
        seconds: 1.0,
        speed_m_s: 2.0,
        ..Params::default()
    };
    let want = coupled_frequencies(&p, 6);
    let o = simulate(&p).unwrap();
    // 윗막 부피와 아랫막 부피를 더하고 뺀 신호에 서로 다른 결합 모드가 실린다.
    let mut measured: Vec<f64> = Vec::new();
    for sign in [1.0, -1.0] {
        let v: Vec<f64> = o
            .batter_volume
            .iter()
            .zip(&o.resonant_volume)
            .map(|(a, b)| a + sign * b)
            .collect();
        // 부피 변위의 2차 차분(가속도)으로 바꿔 저주파 드리프트를 없앤다.
        let acc: Vec<f64> = v.windows(3).map(|w| w[0] - 2.0 * w[1] + w[2]).collect();
        let peak = acc.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        let d = diagnose(&acc.iter().map(|x| x / peak).collect::<Vec<_>>(), 48_000).unwrap();
        measured.extend(d.mode_peaks.iter().map(|m| m.hz));
    }
    println!("oracle {:?}", &want[..4]);
    println!("measured {measured:?}");
    for f in &want[..3] {
        let best = measured
            .iter()
            .map(|m| (m / f - 1.0).abs())
            .fold(f64::INFINITY, f64::min);
        println!("{f:.2} Hz -> {:+.3}%", best * 100.0);
        assert!(best < 0.01, "{f} Hz: 최소 오차 {best}");
    }
}

#[test]
fn air_coupling_moves_the_resonant_head() {
    // 공기가 없으면 윗막을 쳐도 아랫막은 움직이지 않는다.
    let run = |air| {
        simulate(&Params {
            air,
            strainer_on: false,
            seconds: 0.05,
            ..Params::default()
        })
        .unwrap()
    };
    let peak = |v: &[f64]| v.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    assert_eq!(peak(&run(false).resonant_volume), 0.0);
    assert!(peak(&run(true).resonant_volume) > 0.0);
}

#[test]
fn dry_radiation_matches_low_frequency_monopole() {
    // 저주파에서는 배플 원판의 음압이 부피 가속도 하나로 정해진다:
    // p(t) = ±ρ0/(2πs)·V''(t - s/c). 윗막은 -(아래로 움직이면 희박), 아랫막은 +(아래가 바깥).
    let o = simulate(&Params {
        strainer_on: false,
        seconds: 0.2,
        ..Params::default()
    })
    .unwrap();
    let fs = 48_000.0;
    let rho0 = ignd_core::radiation::AIR_DENSITY;
    let c = ignd_core::radiation::SOUND_SPEED;
    for (volume, pressure, sign, z) in [
        (&o.batter_volume, &o.batter_pressure, -1.0, 1.0),
        (&o.resonant_volume, &o.resonant_pressure, 1.0, 1.0 + 0.1397),
    ] {
        let acc = |i: usize| (volume[i] - 2.0 * volume[i - 1] + volume[i - 2]) * fs * fs;
        // 예상 신호: 지연은 1/c·z ~ 1/c·√(z²+R²) 사이이므로 정수 지연으로 근사한다.
        let delay = (z / c * fs).round() as usize;
        let expected = |i: usize| sign * rho0 / (2.0 * PI * z) * acc(i - delay);
        // 20 ms 이후의 저역 구간. 같은 부호(양의 상관)이고 크기 비율이 거리 변화 안에 있어야 한다.
        let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
        for (i, &p) in pressure.iter().enumerate().take(9000).skip(1000) {
            let q = expected(i);
            xy += p * q;
            xx += q * q;
            yy += p * p;
        }
        let corr = xy / (xx * yy).sqrt();
        assert!(corr > 0.97, "상관 {corr}");
        let ratio = (yy / xx).sqrt();
        assert!((0.94..=1.01).contains(&ratio), "크기 비율 {ratio}");
    }
}

fn extra_wires(damping: bool) -> Params {
    Params {
        fs: 96_000.0,
        damping,
        wire_extra: ignd_core::snare::WireExtra {
            bending_n_m2: 1.4e-4,
            hf_damping_m2_s: 1e-2,
            contact_loss_s_m: 1.0,
        },
        ..Params::default()
    }
}

#[test]
fn wire_extra_energy_is_conserved_short() {
    check_energy_of(extra_wires(true), 0.01, &[5.0]);
}

#[test]
#[ignore = "되살아남 실험의 안정성 전체(0.12 s), --release로 실행"]
fn wire_extra_energy_is_conserved_full() {
    check_energy_of(extra_wires(true), 0.12, &[1.0, 5.0, 15.0, 30.0]);
}

#[test]
fn wire_extra_rejects_preload_and_unstable_grid() {
    let base = extra_wires(true);
    assert!(simulate(&Params {
        wire_preload_m: 1e-3,
        ..base
    })
    .is_err());
    let mut stiff = base;
    stiff.wire_extra.bending_n_m2 = 1.0;
    assert!(simulate(&stiff).is_err());
}

fn check_air(inside: bool, outside: bool, seconds: f64, speeds: &[f64]) {
    check_air_grid(inside, outside, None, seconds, speeds);
}

/// `coarse`는 성긴 바깥 공기(반 칸 질량 보정)의 층 수다.
fn check_air_grid(
    inside: bool,
    outside: bool,
    coarse: Option<usize>,
    seconds: f64,
    speeds: &[f64],
) {
    for &speed_m_s in speeds {
        for strainer_on in [false, true] {
            for damping in [false, true] {
                let o = simulate(&Params {
                    fs: 96_000.0,
                    seconds,
                    speed_m_s,
                    strainer_on,
                    damping,
                    record_energy: true,
                    air_volume: Some(ignd_core::air::AirVolume {
                        inside,
                        outside,
                        margin_m: 0.04,
                        absorbing: damping,
                        layers: coarse,
                        graded: false,
                        wall_mass: coarse.is_some(),
                    }),
                    ..Params::default()
                })
                .unwrap();
                assert!(!o.diverged);
                let tag = format!("{inside} {outside} {speed_m_s} on={strainer_on}");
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
        }
    }
}

#[test]
fn volume_air_energy_is_conserved_short() {
    check_air(true, true, 0.002, &[5.0]);
}

#[test]
#[ignore = "공기 실험의 O1 전체, --release로 실행"]
fn volume_air_energy_is_conserved_full() {
    for (inside, outside) in [(true, false), (false, true), (true, true)] {
        check_air(inside, outside, 0.03, &[1.0, 15.0]);
    }
}

fn with_air(inside: bool, outside: bool) -> Params {
    Params {
        fs: 96_000.0,
        seconds: 0.004,
        strainer_on: false,
        air_volume: Some(ignd_core::air::AirVolume {
            inside,
            outside,
            margin_m: 0.04,
            absorbing: true,
            layers: None,
            graded: false,
            wall_mass: false,
        }),
        ..Params::default()
    }
}

/// 안쪽 3차원 공기는 균일 압력 공동을 대신하며(둘을 겹치지 않음) 아랫막을 실제로 움직인다.
#[test]
fn volume_air_replaces_the_uniform_cavity_and_couples_the_heads() {
    let base = with_air(true, false);
    let a = simulate(&base).unwrap();
    let b = simulate(&Params { air: false, ..base }).unwrap();
    assert_eq!(a.pressure, b.pressure);
    let moved = a.resonant_volume.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let driven = a.batter_volume.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    assert!(moved > 0.05 * driven, "{moved} {driven}");
}

/// 바깥 공기를 켜면 출력이 달라진다(결합이 빠지지 않았음).
#[test]
fn outside_air_changes_the_response() {
    let a = simulate(&with_air(false, true)).unwrap();
    let b = simulate(&with_air(false, false)).unwrap();
    assert_ne!(a.pressure, b.pressure);
    assert!(a.resonant_volume.iter().any(|v| *v != 0.0));
}

#[test]
fn performance_rejects_the_volume_air() {
    use ignd_core::performance::{perform, Performance, Strike};
    let score = Performance {
        strikes: vec![Strike {
            time_s: 0.0,
            position: [0.0, 0.3],
            speed_m_s: 5.0,
        }],
        ..Performance::default()
    };
    assert!(perform(&with_air(true, true), &score).is_err());
}

#[test]
fn coarse_air_energy_is_conserved_short() {
    check_air_grid(false, true, Some(4), 0.004, &[5.0]);
}

#[test]
#[ignore = "성긴 공기의 V3 전체, --release로 실행"]
fn coarse_air_energy_is_conserved_full() {
    for layers in [4, 6, 8] {
        check_air_grid(false, true, Some(layers), 0.03, &[1.0, 15.0]);
    }
}

#[test]
fn coarse_air_rejects_an_unstable_grid() {
    let mut p = with_air(false, true);
    if let Some(a) = &mut p.air_volume {
        a.layers = Some(1);
    }
    assert!(simulate(&p).is_err());
    if let Some(a) = &mut p.air_volume {
        a.layers = Some(4);
        a.graded = true;
    }
    assert!(simulate(&Params { fs: 22_050.0, ..p }).is_err());
}

#[test]
fn wall_mass_rejects_tension_modulation() {
    let mut p = with_air(false, true);
    if let Some(a) = &mut p.air_volume {
        a.layers = Some(4);
        a.wall_mass = true;
    }
    assert!(simulate(&p).is_ok());
    p.tension_modulation = 1.0e5;
    assert!(simulate(&p).is_err());
}

fn coarse_c8(damping: bool) -> ignd_core::air::AirVolume {
    ignd_core::air::AirVolume {
        inside: false,
        outside: true,
        margin_m: 0.04,
        absorbing: damping,
        layers: Some(8),
        graded: false,
        wall_mass: true,
    }
}

/// 2단계: 처짐(포물선 간격)과 줄별 간격 편차가 있어도 에너지 합격선은 같다.
#[test]
fn wire_gap_energy_is_conserved_with_coarse_air() {
    for (wire_sag_m, wire_gap_spread_m) in [(8.0e-5, 0.0), (0.0, 1.0e-4), (8.0e-5, 1.0e-4)] {
        for speed_m_s in [1.0, 15.0] {
            for damping in [false, true] {
                let o = simulate(&Params {
                    fs: 96_000.0,
                    seconds: 0.01,
                    speed_m_s,
                    damping,
                    record_energy: true,
                    wire_sag_m,
                    wire_gap_spread_m,
                    air_volume: Some(coarse_c8(damping)),
                    ..Params::default()
                })
                .unwrap();
                assert!(!o.diverged);
                assert!(o.wire_contacts > 0, "{wire_sag_m} {wire_gap_spread_m}");
                let tag = format!("{wire_sag_m} {wire_gap_spread_m} {speed_m_s}");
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
        }
    }
}

/// 처짐은 간격이다: 커질수록 닿는 일이 줄고, 지나치게 크면 닿지 않는다.
#[test]
fn wire_sag_opens_a_gap_under_the_head() {
    let contacts = |wire_sag_m| {
        simulate(&Params {
            seconds: 0.03,
            speed_m_s: 5.0,
            wire_sag_m,
            ..Params::default()
        })
        .unwrap()
        .wire_contacts
    };
    let (none, small, huge) = (contacts(0.0), contacts(1.0e-4), contacts(5.0e-2));
    assert!(small > 0 && small < none, "{none} {small}");
    assert!(huge < small / 2, "{small} {huge}");
}

#[test]
fn wire_sag_is_rejected_with_extra_wire_properties() {
    let p = Params {
        wire_sag_m: 1.0e-4,
        wire_extra: ignd_core::snare::WireExtra {
            contact_loss_s_m: 0.1,
            ..Default::default()
        },
        ..Params::default()
    };
    assert!(simulate(&p).is_err());
}

#[test]
fn performance_rejects_the_wire_sag() {
    use ignd_core::performance::{perform, Performance, Strike};
    let score = Performance {
        strikes: vec![Strike {
            time_s: 0.0,
            position: [0.0, 0.3],
            speed_m_s: 5.0,
        }],
        ..Performance::default()
    };
    let p = Params {
        seconds: 0.01,
        ..Params::default()
    };
    assert!(perform(&p, &score).is_ok());
    assert!(perform(
        &Params {
            wire_sag_m: 1.0e-4,
            ..p
        },
        &score
    )
    .is_err());
}

/// 처짐의 모양: 끝에서 0, 가운데에서 sag, 1/4 지점에서 0.75·sag, 예압은 더해진다.
#[test]
fn wire_gap_is_a_parabola() {
    use ignd_core::snare::gap_at;
    let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-15, "{a} {b}");
    close(gap_at(0, 7, 0.0, 8.0e-5), 0.0);
    close(gap_at(8, 7, 0.0, 8.0e-5), 0.0);
    close(gap_at(4, 7, 0.0, 8.0e-5), -8.0e-5);
    close(gap_at(2, 7, 0.0, 8.0e-5), -6.0e-5);
    close(gap_at(6, 7, 3.0e-5, 8.0e-5), -3.0e-5);
}

/// 3단계: 끝을 막에 붙여도 에너지 합격선은 같다(성긴 바깥 공기 포함).
fn check_attached_ends(seconds: f64, speeds: &[f64], coarse: bool) {
    for tension_n in [2.5, 5.0, 10.0] {
        for &speed_m_s in speeds {
            for damping in [false, true] {
                let base = Params::default();
                let o = simulate(&Params {
                    fs: 96_000.0,
                    seconds,
                    speed_m_s,
                    damping,
                    record_energy: true,
                    wire_ends_on_head: true,
                    wire: ignd_core::snare::Wire {
                        tension_n,
                        ..base.wire
                    },
                    air_volume: coarse.then(|| coarse_c8(damping)),
                    ..base
                })
                .unwrap();
                assert!(!o.diverged);
                assert!(o.wire_contacts > 0);
                let tag = format!("T {tension_n} v {speed_m_s} coarse {coarse}");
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
        }
    }
}

#[test]
fn attached_ends_conserve_energy_short() {
    check_attached_ends(0.01, &[1.0, 15.0], false);
    check_attached_ends(0.004, &[15.0], true);
}

#[test]
#[ignore = "3단계의 에너지 전체(0.03 s), --release로 실행"]
fn attached_ends_conserve_energy_full() {
    check_attached_ends(0.03, &[1.0, 15.0], false);
    check_attached_ends(0.03, &[1.0, 15.0], true);
}

/// 끝을 붙이면 소리가 달라지고, 스트레이너를 끄면 아무 일도 없다.
#[test]
fn attached_ends_only_act_with_the_wires_on() {
    let on = Params {
        seconds: 0.02,
        ..Params::default()
    };
    let attached = Params {
        wire_ends_on_head: true,
        ..on
    };
    let (a, b) = (simulate(&on).unwrap(), simulate(&attached).unwrap());
    assert_ne!(a.pressure, b.pressure);
    let off = |p: Params| {
        simulate(&Params {
            strainer_on: false,
            ..p
        })
        .unwrap()
        .pressure
    };
    assert_eq!(off(on), off(attached));
}

#[test]
fn attached_ends_reject_preload_and_extra_options() {
    let base = Params {
        seconds: 0.005,
        wire_ends_on_head: true,
        ..Params::default()
    };
    assert!(simulate(&base).is_ok());
    // 순수한 틈(처짐)은 함께 쓸 수 있다.
    assert!(simulate(&Params {
        wire_sag_m: 8.0e-5,
        ..base
    })
    .is_ok());
    for bad in [
        Params {
            wire_preload_m: 1.0e-4,
            ..base
        },
        Params {
            wire_gap_spread_m: 1.0e-5,
            ..base
        },
        Params {
            wire_sag_m: -1.0e-5,
            ..base
        },
        Params {
            record_wires: true,
            ..base
        },
        Params {
            wire_extra: ignd_core::snare::WireExtra {
                hf_damping_m2_s: 1.0e-4,
                ..Default::default()
            },
            ..base
        },
    ] {
        assert!(simulate(&bad).is_err());
    }
}

#[test]
fn performance_rejects_attached_ends() {
    use ignd_core::performance::{perform, Performance, Strike};
    let score = Performance {
        strikes: vec![Strike {
            time_s: 0.0,
            position: [0.0, 0.3],
            speed_m_s: 5.0,
        }],
        ..Performance::default()
    };
    let p = Params {
        seconds: 0.01,
        wire_ends_on_head: true,
        ..Params::default()
    };
    assert!(perform(&p, &score).is_err());
}

/// 4단계: 막 손실을 문헌 값으로 바꿔도 감쇠 에너지 합격선은 같다.
#[test]
fn literature_head_loss_never_gains_energy() {
    for (attached, speed_m_s) in [(false, 1.0), (false, 15.0), (true, 15.0)] {
        for coarse in [false, true] {
            let base = Params::default();
            let o = simulate(&Params {
                fs: 96_000.0,
                seconds: 0.01,
                speed_m_s,
                record_energy: true,
                wire_ends_on_head: attached,
                wire_tension_spread: 0.2,
                head_loss: Some((20.0, 5.0e-4)),
                wire: ignd_core::snare::Wire {
                    damping_per_s: 1.0,
                    ..base.wire
                },
                air_volume: coarse.then(|| coarse_c8(true)),
                ..base
            })
            .unwrap();
            assert!(!o.diverged);
            assert!(
                o.max_step_increase < MAX_STEP_INCREASE,
                "{}",
                o.max_step_increase
            );
        }
    }
}

#[test]
fn head_loss_is_checked() {
    let base = Params {
        seconds: 0.005,
        ..Params::default()
    };
    let run = |loss| {
        simulate(&Params {
            head_loss: Some(loss),
            ..base
        })
    };
    assert!(run((20.0, 5.0e-4)).is_ok());
    // 0.01은 윗막만 격자의 한계를 넘는다(아랫막은 가벼워 안 넘는다).
    for bad in [
        (-1.0, 5.0e-4),
        (20.0, -1.0),
        (20.0, 0.01),
        (20.0, 1.0),
        (f64::NAN, 5.0e-4),
    ] {
        assert!(run(bad).is_err());
    }
}

#[test]
fn performance_rejects_the_head_loss() {
    use ignd_core::performance::{perform, Performance, Strike};
    let score = Performance {
        strikes: vec![Strike {
            time_s: 0.0,
            position: [0.0, 0.3],
            speed_m_s: 5.0,
        }],
        ..Performance::default()
    };
    let p = Params {
        seconds: 0.01,
        head_loss: Some((20.0, 5.0e-4)),
        ..Params::default()
    };
    assert!(perform(&p, &score).is_err());
}

#[test]
fn head_loss_rates_follow_the_literature_form() {
    use ignd_core::snare::{head_loss_rates, Head};
    let head = Head {
        tension_n_per_m: 3000.0,
        area_density_kg_m2: 0.106,
    };
    let (b0, b1) = head_loss_rates(&head, (20.0, 5.0e-4));
    assert!((b0 - 10.0).abs() < 1e-12);
    // γ에서 σ1의 몫 σ1k²/2 = B1ω², ω² = (T/ρ)k²
    let c2 = 3000.0 / 0.106;
    assert!((b1 * c2 - 2.5e-4).abs() < 1e-15);
}

/// σ1 = 0인 막의 부피 진동은 진폭이 exp(−σ0t/2)로 준다(공기·와이어 없음). 두 막 모두 손실이 걸린다.
#[test]
fn both_heads_receive_the_loss() {
    let run = |air| {
        simulate(&Params {
            seconds: 0.12,
            strainer_on: false,
            air,
            head_loss: Some((200.0, 0.0)),
            ..Params::default()
        })
        .unwrap()
    };
    let power = |z: &[f64], a: f64, b: f64| {
        let n = z.len() as f64;
        let w = &z[(a / 0.12 * n) as usize..(b / 0.12 * n) as usize];
        w.iter().map(|v| v * v).sum::<f64>() / w.len() as f64
    };
    // 진폭 100/s, 에너지 200/s: 0.03 s 뒤 exp(−6)
    let want = (-6.0f64).exp();
    let alone = run(false);
    let batter = power(&alone.batter_volume, 0.07, 0.10) / power(&alone.batter_volume, 0.04, 0.07);
    assert!(
        batter / want > 0.67 && batter / want < 1.5,
        "{batter} {want}"
    );
    let coupled = run(true);
    let resonant =
        power(&coupled.resonant_volume, 0.07, 0.10) / power(&coupled.resonant_volume, 0.04, 0.07);
    assert!(
        resonant / want > 0.67 && resonant / want < 1.5,
        "{resonant} {want}"
    );
}

/// 5단계: 점성이 있는 3차원 공기는 에너지를 늘리지 않는다(와이어·끝 부착·문헌 손실 포함).
fn check_viscous_air(seconds: f64, speeds: &[f64], modes: &[(bool, bool)]) {
    for &(inside, outside) in modes {
        for &speed_m_s in speeds {
            for damping in [false, true] {
                let base = Params::default();
                let o = simulate(&Params {
                    fs: 96_000.0,
                    seconds,
                    speed_m_s,
                    damping,
                    record_energy: true,
                    air_viscosity_m: 2.0e-6,
                    wire_ends_on_head: true,
                    head_loss: Some((20.0, 5.0e-4)),
                    air_volume: Some(ignd_core::air::AirVolume {
                        inside,
                        outside,
                        margin_m: 0.04,
                        absorbing: true,
                        layers: None,
                        graded: false,
                        wall_mass: false,
                    }),
                    ..base
                })
                .unwrap();
                assert!(!o.diverged);
                let tag = format!("{inside} {outside} {speed_m_s} {damping}");
                assert!(
                    o.max_step_increase < MAX_STEP_INCREASE,
                    "{tag}: {}",
                    o.max_step_increase
                );
            }
        }
    }
}

#[test]
fn viscous_air_never_gains_energy_short() {
    check_viscous_air(0.002, &[5.0], &[(true, true)]);
}

#[test]
#[ignore = "5단계의 에너지 전체(0.03 s), --release로 실행"]
fn viscous_air_never_gains_energy_full() {
    check_viscous_air(
        0.03,
        &[1.0, 15.0],
        &[(true, false), (false, true), (true, true)],
    );
}

#[test]
fn air_viscosity_is_checked_and_changes_the_sound() {
    let base = with_air(true, true);
    let a = simulate(&base).unwrap();
    let b = simulate(&Params {
        air_viscosity_m: 2.0e-6,
        ..base
    })
    .unwrap();
    assert_ne!(a.pressure, b.pressure);
    assert!(simulate(&Params {
        air_viscosity_m: -1.0e-6,
        ..base
    })
    .is_err());
    // 3차원 공기가 없으면 거부한다.
    assert!(simulate(&Params {
        air_viscosity_m: 2.0e-6,
        seconds: 0.002,
        ..Params::default()
    })
    .is_err());
}

#[test]
fn performance_rejects_the_air_viscosity() {
    use ignd_core::performance::{perform, Performance, Strike};
    let score = Performance {
        strikes: vec![Strike {
            time_s: 0.0,
            position: [0.0, 0.3],
            speed_m_s: 5.0,
        }],
        ..Performance::default()
    };
    let p = Params {
        seconds: 0.01,
        air_viscosity_m: 2.0e-6,
        ..Params::default()
    };
    assert!(perform(&p, &score).is_err());
}

/// 6단계: 마이크를 켜도 다른 출력은 비트까지 같고, 점마다 한 줄을 낸다. 공기가 없으면 거부한다.
#[test]
fn mics_only_add_an_output() {
    use ignd_core::snare::simulate_with_mics;
    let p = with_air(false, true);
    let plain = simulate(&p).unwrap();
    let at = [[0.1, 0.0, 0.02], [0.1, 0.0, -0.1397 - 0.02]];
    // with_air의 여유(0.04 m) 안의 점이다.
    let o = simulate_with_mics(&p, &at).unwrap();
    assert_eq!(plain.pressure, o.pressure);
    assert_eq!(plain.wire_force, o.wire_force);
    assert_eq!(o.mics.len(), 2);
    assert!(o.mics.iter().all(|m| m.len() == o.pressure.len()));
    let peak = |m: &[f64]| m.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    // 타격 쪽 윗마이크가 아랫마이크보다 먼저, 더 크게 들린다.
    assert!(peak(&o.mics[0]) > peak(&o.mics[1]));
    let first = |m: &[f64]| m.iter().position(|v| v.abs() > 0.02 * peak(m)).unwrap();
    assert!(first(&o.mics[0]) < first(&o.mics[1]));
    assert!(simulate_with_mics(&Params::default(), &at).is_err());
    assert!(simulate_with_mics(&p, &[[0.0, 0.0, 0.0]]).is_err());
    // 두 막 사이(통 안)의 점도 거부한다.
    assert!(simulate_with_mics(&p, &[[0.0, 0.0, -0.07]]).is_err());
}

/// S1: OFF에서 윗막 근처의 마이크와 같은 점의 Rayleigh 관측점이 100–500 Hz에서 3 dB 안이다.
#[test]
#[ignore = "6단계의 S1(0.1 s, CFL 공기), --release로 실행"]
fn mic_agrees_with_rayleigh_near_the_batter() {
    use ignd_core::snare::{simulate_with, simulate_with_mics};
    let mut p = with_air(false, true);
    p.seconds = 0.1;
    if let Some(a) = &mut p.air_volume {
        a.margin_m = 0.12;
    }
    let at = [[0.07, 0.0, 0.04]];
    let mic = &simulate_with_mics(&p, &at).unwrap().mics[0];
    let ray = &simulate_with(&p, &at).unwrap().probes[0];
    let energy = |x: &[f64]| {
        let mut sum = 0.0;
        for hz in (100..=500).step_by(10) {
            let w = 2.0 * std::f64::consts::PI * f64::from(hz) / 96_000.0;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in x.iter().enumerate() {
                re += v * (w * i as f64).cos();
                im += v * (w * i as f64).sin();
            }
            sum += re * re + im * im;
        }
        sum
    };
    let db = 10.0 * (energy(mic) / energy(ray)).log10();
    println!("mic / rayleigh {db:.2} dB");
    assert!(db.abs() < 3.0, "{db}");
}

/// 8단계: 끝 부착, 처짐, 장력 변조, 점성 공기를 함께 켜도 에너지 합격선은 같다.
fn check_strength_options(seconds: f64, speeds: &[f64]) {
    for &speed_m_s in speeds {
        for damping in [false, true] {
            let base = Params::default();
            let o = simulate(&Params {
                fs: 96_000.0,
                seconds,
                speed_m_s,
                damping,
                record_energy: true,
                wire_ends_on_head: true,
                wire_sag_m: 8.0e-5,
                wire_tension_spread: 0.2,
                head_loss: Some((20.0, 5.0e-4)),
                tension_modulation: 4.9e5,
                tension_headroom: 4.0,
                air_viscosity_m: if damping { 2.0e-6 } else { 0.0 },
                air_volume: Some(ignd_core::air::AirVolume {
                    inside: true,
                    outside: true,
                    margin_m: 0.04,
                    absorbing: damping,
                    layers: None,
                    graded: false,
                    wall_mass: false,
                }),
                ..base
            })
            .unwrap();
            assert!(!o.diverged);
            assert_eq!(o.tension_overrun, 0);
            assert!(o.peak_tension_ratio > 1.0);
            if damping {
                assert!(
                    o.max_step_increase < MAX_STEP_INCREASE,
                    "{speed_m_s}: {}",
                    o.max_step_increase
                );
            } else {
                assert!(
                    o.energy_drift < MAX_DRIFT,
                    "{speed_m_s}: {}",
                    o.energy_drift
                );
            }
        }
    }
}

#[test]
fn strength_options_conserve_energy_short() {
    check_strength_options(0.002, &[5.0]);
}

#[test]
#[ignore = "8단계의 에너지 전체(0.03 s), --release로 실행"]
fn strength_options_conserve_energy_full() {
    check_strength_options(0.03, &[1.0, 10.0]);
}

/// 끝 부착과 처짐을 함께 쓰면 처음에는 닿지 않고, 처짐이 크면 접촉이 준다.
#[test]
fn sag_with_attached_ends_opens_the_gap() {
    let contacts = |wire_sag_m| {
        simulate(&Params {
            seconds: 0.03,
            wire_ends_on_head: true,
            wire_sag_m,
            ..Params::default()
        })
        .unwrap()
        .wire_contacts
    };
    let (none, some, huge) = (contacts(0.0), contacts(8.0e-5), contacts(1.0e-2));
    assert!(some < none, "{none} {some}");
    assert!(huge < some / 2, "{some} {huge}");
}

fn gel_pad() -> ignd_core::snare::Gel {
    ignd_core::snare::Gel {
        center_m: [-0.1031, -0.1031],
        mass_kg: 4.0e-3,
        area_m2: 1.2e-3,
        resonance_hz: 400.0,
        damping_ratio: 0.3,
    }
}

/// 9단계: 젤이 있어도 에너지 합격선은 같다(무감쇠·강체 경계 드리프트, 감쇠·흡수 증가).
fn check_gel_energy(seconds: f64, speeds: &[f64], coarse: bool) {
    for &speed_m_s in speeds {
        for damping in [false, true] {
            let base = Params::default();
            let o = simulate(&Params {
                fs: 96_000.0,
                seconds,
                speed_m_s,
                damping,
                record_energy: true,
                head_loss: damping.then_some((20.0, 5.0e-4)),
                air_viscosity_m: if damping { 2.0e-6 } else { 0.0 },
                gel: Some(gel_pad()),
                air_volume: Some(if coarse {
                    coarse_c8(damping)
                } else {
                    ignd_core::air::AirVolume {
                        inside: true,
                        outside: true,
                        margin_m: 0.04,
                        absorbing: damping,
                        layers: None,
                        graded: false,
                        wall_mass: false,
                    }
                }),
                ..base
            })
            .unwrap();
            assert!(!o.diverged);
            let tag = format!("{speed_m_s} {damping} {coarse}");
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
    }
}

#[test]
fn gel_conserves_energy_short() {
    check_gel_energy(0.004, &[5.0], true);
    check_gel_energy(0.002, &[5.0], false);
}

#[test]
#[ignore = "9단계의 에너지 전체(0.03 s), --release로 실행"]
fn gel_conserves_energy_full() {
    check_gel_energy(0.03, &[1.0, 10.0], true);
    check_gel_energy(0.03, &[1.0, 10.0], false);
}

#[test]
fn gel_changes_the_sound_and_is_checked() {
    let mut p = with_air(false, true);
    p.seconds = 0.003;
    let plain = simulate(&p).unwrap();
    let gel = |g| simulate(&Params { gel: Some(g), ..p });
    assert_ne!(plain.pressure, gel(gel_pad()).unwrap().pressure);
    // 값이 0이거나 음수, 막 밖, 타격점과 겹침, 너무 단단함
    let g = gel_pad();
    for bad in [
        ignd_core::snare::Gel { mass_kg: 0.0, ..g },
        ignd_core::snare::Gel {
            resonance_hz: -1.0,
            ..g
        },
        ignd_core::snare::Gel { area_m2: 0.0, ..g },
        ignd_core::snare::Gel {
            center_m: [1.0, 0.0],
            ..g
        },
        ignd_core::snare::Gel {
            resonance_hz: 20_000.0,
            ..g
        },
        // 타격점은 (0, 0.3R)
        ignd_core::snare::Gel {
            center_m: [0.0, 0.3 * 0.1778],
            ..g
        },
    ] {
        assert!(gel(bad).is_err(), "{bad:?}");
    }
    // 장력 변조와, 3차원 공기 없이는 쓸 수 없다
    assert!(simulate(&Params {
        tension_modulation: 1.0e5,
        gel: Some(g),
        ..p
    })
    .is_err());
    assert!(simulate(&Params {
        gel: Some(g),
        seconds: 0.003,
        ..Params::default()
    })
    .is_err());
}

#[test]
fn performance_rejects_the_gel() {
    use ignd_core::performance::{perform, Performance, Strike};
    let score = Performance {
        strikes: vec![Strike {
            time_s: 0.0,
            position: [0.0, 0.3],
            speed_m_s: 5.0,
        }],
        ..Performance::default()
    };
    let p = Params {
        seconds: 0.01,
        gel: Some(gel_pad()),
        ..Params::default()
    };
    assert!(perform(&p, &score).is_err());
}

/// 조각은 막에 떠 있는 질량이다: 두께 공진보다 낮은 모드에서는 막을 무겁게 해 음이 낮아진다(바닥에 묶인 스프링이면 높아진다).
#[test]
fn gel_loads_the_head_as_a_floating_mass() {
    let run = |gel| {
        let o = simulate(&Params {
            fs: 96_000.0,
            seconds: 0.1,
            strainer_on: false,
            air: false,
            gel,
            air_volume: Some(coarse_c8(true)),
            ..Params::default()
        })
        .unwrap();
        // 윗막의 부피 변위가 0을 지나는 횟수로 낮은 모드의 진동수를 비교한다.
        let v = &o.batter_volume[960..];
        let hits: Vec<usize> = (1..v.len())
            .filter(|i| v[i - 1] < 0.0 && v[*i] >= 0.0)
            .collect();
        (hits.len() - 1) as f64 / (hits[hits.len() - 1] - hits[0]) as f64 * 96_000.0
    };
    let plain = run(None);
    let loaded = run(Some(ignd_core::snare::Gel {
        center_m: [0.0, -0.05],
        mass_kg: 1.5e-2,
        area_m2: 1.2e-3,
        resonance_hz: 600.0,
        damping_ratio: 0.1,
    }));
    assert!(loaded < 0.97 * plain, "{plain} {loaded}");
}
