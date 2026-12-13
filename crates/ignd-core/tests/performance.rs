//! G1 마무리의 사전 등록 기준(experiments/log.md): 연타, 스트레이너 전환, 에너지, 클릭 Guard.
#![allow(clippy::disallowed_methods)]

use ignd_core::guard::{click_guard, ClickVerdict};
use ignd_core::performance::{perform, Performance, Strike, Switch, LEVER_TIME_S};
use ignd_core::snare::{simulate, Output, Params};

fn hit(time_s: f64, position: [f64; 2], speed_m_s: f64) -> Strike {
    Strike {
        time_s,
        position,
        speed_m_s,
    }
}

fn score(strikes: Vec<Strike>, switches: Vec<Switch>) -> Performance {
    Performance { strikes, switches }
}

fn run(p: &Params, s: &Performance) -> Output {
    let o = perform(p, s).unwrap();
    assert!(!o.diverged);
    o
}

/// F5: 타격 하나짜리 연주는 기존 단타 시뮬레이션과 비트 단위로 같다.
#[test]
fn a_single_strike_is_bit_identical_to_the_one_hit_solver() {
    // 예압(Stage 2 B부터 두 솔버가 같은 와이어 좌표를 씀)도 비트 단위로 같다.
    for (strainer_on, wire_preload_m) in [(true, 0.0), (false, 0.0), (true, 2.0e-4)] {
        let p = Params {
            seconds: 0.03,
            strainer_on,
            wire_preload_m,
            ..Params::default()
        };
        let a = simulate(&p).unwrap();
        let b = run(&p, &score(vec![hit(0.0, [0.0, 0.3], 5.0)], vec![]));
        let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        assert!(
            bits(&a.pressure) == bits(&b.pressure),
            "ON={strainer_on} preload={wire_preload_m}"
        );
        assert_eq!(a.wire_contacts, b.wire_contacts);
    }
}

/// F3b의 조건: OFF에서는 10 m/s 타격에도 와이어가 닿지 않는다.
#[test]
fn released_wires_do_not_touch_the_head() {
    let o = run(
        &Params {
            seconds: 0.1,
            strainer_on: false,
            speed_m_s: 10.0,
            ..Params::default()
        },
        &score(
            vec![hit(0.0, [0.0, 0.3], 10.0)],
            vec![Switch {
                time_s: 0.09,
                engaged: true,
            }],
        ),
    );
    let before = o.wire_force[..(0.085 * 48_000.0) as usize]
        .iter()
        .fold(0.0f64, |m, f| m.max(*f));
    assert_eq!(before, 0.0);
}

fn f4_scenario() -> (Params, Performance) {
    let p = Params {
        seconds: 0.18,
        wire_preload_m: 2.0e-4,
        ..Params::default()
    };
    let s = score(
        vec![
            hit(0.0, [0.0, 0.3], 5.0),
            // 울리는 중의 둘째 타격
            hit(0.02, [0.2, -0.1], 8.0),
            // 겹치는 팁(같은 자리, 2 ms 차이)
            hit(0.07, [0.0, 0.3], 4.0),
            hit(0.0715, [0.005, 0.3], 4.0),
        ],
        vec![
            Switch {
                time_s: 0.04,
                engaged: false,
            },
            Switch {
                time_s: 0.11,
                engaged: true,
            },
        ],
    );
    (p, s)
}

#[test]
fn energy_balance_with_hits_switches_and_lever_work() {
    let (p, s) = f4_scenario();
    for damping in [false, true] {
        let o = run(
            &Params {
                damping,
                record_energy: true,
                ..p
            },
            &s,
        );
        assert!(o.lever_work_j.abs() > 0.0);
        if damping {
            assert!(o.max_step_increase < 1e-11, "{}", o.max_step_increase);
        } else {
            assert!(o.energy_drift < 1e-9, "{}", o.energy_drift);
        }
    }
}

/// F4: OFF 전환과 ON 전환이 끝까지 진행된 뒤에도, 되돌리는 도중에 다시 쳐도 에너지 수지가 맞는다.
#[test]
#[ignore = "등록 기준 F4 전체(전환 완료), --release로 실행"]
fn energy_balance_with_completed_switches() {
    let full = Performance {
        strikes: vec![
            hit(0.0, [0.0, 0.3], 5.0),
            hit(0.21, [0.1, -0.2], 10.0),
            hit(0.42, [0.0, 0.3], 8.0),
        ],
        switches: vec![
            Switch {
                time_s: 0.03,
                engaged: false,
            },
            Switch {
                time_s: 0.2,
                engaged: true,
            },
        ],
    };
    // 첫 전환은 0.03 + 0.15 < 0.2 s, 둘째 전환은 0.2 + 0.15 < 0.42 s에 끝난다.
    const { assert!(0.03 + LEVER_TIME_S < 0.2 && 0.2 + LEVER_TIME_S < 0.42) };
    for wire_preload_m in [0.0, 2.0e-4] {
        for damping in [false, true] {
            let o = run(
                &Params {
                    seconds: 0.5,
                    wire_preload_m,
                    damping,
                    record_energy: true,
                    ..Params::default()
                },
                &full,
            );
            println!(
                "preload {wire_preload_m} damping {damping}: drift {:.2e} step {:.2e} lever {:.3e} J contacts {}",
                o.energy_drift, o.max_step_increase, o.lever_work_j, o.wire_contacts
            );
            assert!(o.wire_contacts > 0);
            if damping {
                assert!(o.max_step_increase < 1e-11, "{}", o.max_step_increase);
            } else {
                assert!(o.energy_drift < 1e-9, "{}", o.energy_drift);
            }
        }
    }
}

/// F2: 울리는 중에 다시 치면 단타 둘의 합과 다르다.
#[test]
fn a_second_hit_is_not_the_sum_of_two_single_hits() {
    let p = Params {
        seconds: 0.25,
        ..Params::default()
    };
    let (t1, pos, v) = (0.0, [0.0, 0.3], 5.0);
    let both = run(&p, &score(vec![hit(t1, pos, v), hit(0.1, pos, v)], vec![]));
    let one = run(&p, &score(vec![hit(t1, pos, v)], vec![]));
    let shift = (0.1 * p.fs) as usize;
    let (mut num, mut den) = (0.0, 0.0);
    for i in shift..one.pressure.len() {
        let sum = one.pressure[i] + one.pressure[i - shift];
        num += (both.pressure[i] - sum).powi(2);
        den += sum.powi(2);
    }
    assert!((num / den).sqrt() > 0.01, "{}", (num / den).sqrt());
}

/// F3: 전환이 클릭을 만들지 않는다.
#[test]
fn strainer_switches_do_not_click() {
    let p = Params {
        seconds: 0.8,
        ..Params::default()
    };
    let hits = vec![hit(0.0, [0.0, 0.3], 5.0)];
    let cases = [
        (
            "OFF 전환",
            true,
            vec![Switch {
                time_s: 0.25,
                engaged: false,
            }],
        ),
        (
            "ON 전환",
            false,
            vec![Switch {
                time_s: 0.25,
                engaged: true,
            }],
        ),
        (
            "왕복",
            true,
            vec![
                Switch {
                    time_s: 0.2,
                    engaged: false,
                },
                Switch {
                    time_s: 0.45,
                    engaged: true,
                },
            ],
        ),
    ];
    for (name, on, switches) in cases {
        let o = run(
            &Params {
                strainer_on: on,
                ..p
            },
            &score(hits.clone(), switches.clone()),
        );
        for s in &switches {
            let v = click_guard(&o.pressure, p.fs, 0.0, s.time_s, LEVER_TIME_S);
            assert!(v.passed, "{name} {s:?} {v:?}");
        }
    }
}

/// 감지기가 실제로 계단을 잡는지: 같은 신호에 한 샘플 계단을 넣으면 실패해야 한다.
#[test]
fn click_guard_catches_an_artificial_step() {
    let p = Params {
        seconds: 0.5,
        ..Params::default()
    };
    let o = run(&p, &score(vec![hit(0.0, [0.0, 0.3], 5.0)], vec![]));
    let mut x = o.pressure.clone();
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let at = (0.25 * p.fs) as usize;
    let clean = click_guard(&x, p.fs, 0.0, 0.25, LEVER_TIME_S);
    assert!(clean.passed, "{clean:?}");
    for v in &mut x[at..] {
        *v += 0.05 * peak;
    }
    let dirty: ClickVerdict = click_guard(&x, p.fs, 0.0, 0.25, LEVER_TIME_S);
    assert!(!dirty.passed, "{dirty:?}");
    let mut y = o.pressure.clone();
    y[at] += 5.0 * peak;
    assert!(!click_guard(&y, p.fs, 0.0, 0.25, LEVER_TIME_S).passed);
    let mut z = o.pressure;
    z[at] = f64::NAN;
    assert!(!click_guard(&z, p.fs, 0.0, 0.25, LEVER_TIME_S).passed);
}

/// 정리 5: 연구용 프리셋의 설정(막 손실, 성긴 3차원 공기, 점성, 마이크)에서 타격 하나는 한 타 솔버와 비트 단위로 같다.
fn research(seconds: f64) -> Params {
    let base = Params::default();
    let head = |h: ignd_core::snare::Head| ignd_core::snare::Head {
        tension_n_per_m: 4108.2,
        ..h
    };
    Params {
        fs: 96_000.0,
        seconds,
        batter: head(base.batter),
        resonant: head(base.resonant),
        head_loss: Some((20.0, 5.0e-4)),
        air_viscosity_m: 2.0e-6,
        air_volume: Some(ignd_core::air::AirVolume {
            inside: true,
            outside: true,
            margin_m: 0.12,
            absorbing: true,
            layers: Some(8),
            graded: false,
            wall_mass: true,
        }),
        ..base
    }
}

const MICS: [[f64; 3]; 2] = [[0.12446, 0.0, 0.05], [0.12446, 0.0, -0.1897]];

#[test]
fn research_single_strike_is_bit_identical_to_the_one_hit_solver() {
    use ignd_core::performance::perform_with_mics;
    use ignd_core::snare::simulate_with_mics;
    let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    for speed_m_s in [1.0, 10.0] {
        let p = Params {
            speed_m_s,
            ..research(0.02)
        };
        let a = simulate_with_mics(&p, &MICS).unwrap();
        let b = perform_with_mics(
            &p,
            &score(vec![hit(0.0, [0.0, 0.3], speed_m_s)], vec![]),
            &MICS,
        )
        .unwrap();
        assert!(!b.diverged);
        assert!(bits(&a.pressure) == bits(&b.pressure), "{speed_m_s} dry");
        assert!(bits(&a.mics[0]) == bits(&b.mics[0]), "{speed_m_s} mic 0");
        assert!(bits(&a.mics[1]) == bits(&b.mics[1]), "{speed_m_s} mic 1");
        assert!(
            bits(&a.wire_force) == bits(&b.wire_force),
            "{speed_m_s} wires"
        );
        assert!(a.mics[0].iter().any(|v| *v != 0.0));
    }
}

/// Stage 2 (A-1): 공기 질량 보정이 B0를 막 질량에만 지운 뒤에도 프리셋 설정의 한 타 솔버 감쇠 에너지는 스텝마다 늘지 않는다.
#[test]
fn research_one_hit_energy_after_wall_mass_loss_fix() {
    use ignd_core::snare::simulate;
    for speed_m_s in [1.0, 10.0] {
        let o = simulate(&Params {
            speed_m_s,
            record_energy: true,
            ..research(0.02)
        })
        .unwrap();
        assert!(!o.diverged);
        assert!(
            o.max_step_increase < 1e-11,
            "{speed_m_s}: {}",
            o.max_step_increase
        );
    }
}

/// 정리 5: 연타·겹친 팁·전환·레버 일이 있어도 공기와 점성을 더한 에너지 수지가 맞는다(F4와 같은 선).
#[test]
fn research_energy_balance_with_hits_and_switches() {
    let (_, s) = f4_scenario();
    for damping in [false, true] {
        let mut p = Params {
            seconds: 0.08,
            damping,
            record_energy: true,
            ..research(0.08)
        };
        if !damping {
            p.air_viscosity_m = 0.0;
            if let Some(a) = &mut p.air_volume {
                a.absorbing = false;
            }
        }
        let o = ignd_core::performance::perform(&p, &s).unwrap();
        assert!(!o.diverged);
        assert!(o.lever_work_j.abs() > 0.0);
        if damping {
            assert!(o.max_step_increase < 1e-11, "{}", o.max_step_increase);
        } else {
            assert!(o.energy_drift < 1e-9, "{}", o.energy_drift);
        }
    }
}

/// Stage 3B (다): 물리 간격 와이어의 단타는 한 타 솔버와 비트 단위로 같다.
#[test]
fn pitched_wires_single_strike_is_bit_identical_to_the_one_hit_solver() {
    let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    for pitch in [0.0035, 0.001] {
        let p = Params {
            seconds: 0.01,
            wire_pitch_m: Some(pitch),
            ..Params::default()
        };
        let a = simulate(&p).unwrap();
        let b = run(&p, &score(vec![hit(0.0, [0.0, 0.3], 5.0)], vec![]));
        assert!(a.wire_contacts > 0);
        assert!(bits(&a.pressure) == bits(&b.pressure), "{pitch}");
        assert!(bits(&a.wire_force) == bits(&b.wire_force), "{pitch}");
        assert_eq!(a.wire_contacts, b.wire_contacts);
    }
}

/// (가) 연주 엔진: 물리 간격 + 연타·레버 전환의 에너지 수지(F4 장면, 끝이 움직임)
#[test]
fn pitched_wires_energy_balance_with_hits_and_switches() {
    let (base, s) = f4_scenario();
    for damping in [false, true] {
        let p = Params {
            seconds: 0.12,
            damping,
            record_energy: true,
            wire_preload_m: 0.0,
            wire_pitch_m: Some(0.0035),
            ..base
        };
        let o = ignd_core::performance::perform(&p, &s).unwrap();
        assert!(!o.diverged && o.lever_work_j.abs() > 0.0);
        if damping {
            assert!(o.max_step_increase < 1e-11, "{}", o.max_step_increase);
        } else {
            assert!(o.energy_drift < 1e-9, "{}", o.energy_drift);
        }
    }
}

/// Stage 2 (B) 안전 시험 (a): 예압 + 3차원 공기의 단타는 한 타 솔버와 비트 단위로 같다.
#[test]
fn research_preload_single_strike_is_bit_identical_to_the_one_hit_solver() {
    use ignd_core::performance::perform_with_mics;
    use ignd_core::snare::simulate_with_mics;
    let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    for (speed_m_s, wire_preload_m) in [(1.0, 1.0e-4), (10.0, 5.0e-4)] {
        let p = Params {
            speed_m_s,
            wire_preload_m,
            ..research(0.02)
        };
        let a = simulate_with_mics(&p, &MICS).unwrap();
        let b = perform_with_mics(
            &p,
            &score(vec![hit(0.0, [0.0, 0.3], speed_m_s)], vec![]),
            &MICS,
        )
        .unwrap();
        assert!(!b.diverged && a.wire_contacts > 0);
        assert!(bits(&a.pressure) == bits(&b.pressure), "{speed_m_s} dry");
        assert!(bits(&a.mics[0]) == bits(&b.mics[0]), "{speed_m_s} mic 0");
        assert!(bits(&a.mics[1]) == bits(&b.mics[1]), "{speed_m_s} mic 1");
        assert!(
            bits(&a.wire_force) == bits(&b.wire_force),
            "{speed_m_s} wires"
        );
    }
}

/// (b): 예압 + 3차원 공기에서 연타·겹친 팁·레버 전환(풀기·다시 걸기)의 에너지 수지(F4와 같은 선).
#[test]
fn research_preload_energy_balance_with_hits_and_switches() {
    let (_, s) = f4_scenario();
    for damping in [false, true] {
        let mut p = Params {
            damping,
            record_energy: true,
            wire_preload_m: 2.0e-4,
            ..research(0.14)
        };
        if !damping {
            p.air_viscosity_m = 0.0;
            if let Some(a) = &mut p.air_volume {
                a.absorbing = false;
            }
        }
        let o = ignd_core::performance::perform(&p, &s).unwrap();
        assert!(!o.diverged);
        assert!(o.lever_work_j.abs() > 0.0);
        if damping {
            assert!(o.max_step_increase < 1e-11, "{}", o.max_step_increase);
        } else {
            assert!(o.energy_drift < 1e-9, "{}", o.energy_drift);
        }
    }
}

/// (c): 타격이 없으면 예압만으로는 3차원 공기의 마이크에 소리가 나지 않는다(정적 평형에서 시작).
#[test]
fn research_preload_alone_is_silent() {
    use ignd_core::performance::perform_with_mics;
    for wire_preload_m in [1.0e-4, 5.0e-4] {
        let p = Params {
            wire_preload_m,
            ..research(0.05)
        };
        let o = perform_with_mics(&p, &score(vec![], vec![]), &MICS).unwrap();
        assert!(!o.diverged);
        for m in &o.mics {
            let peak = m.iter().fold(0.0f64, |a, v| a.max(v.abs()));
            assert!(peak <= 0.1, "{wire_preload_m}: {peak}");
        }
    }
}

/// 연주 엔진이 받지 않는 것: 3차원 공기와 줄별 간격 편차, 그리고 다른 실험 옵션(예압은 Stage 2 B부터 받음)
#[test]
fn performance_still_rejects_the_other_options() {
    let s = score(vec![hit(0.0, [0.0, 0.3], 5.0)], vec![]);
    let r = research(0.005);
    assert!(ignd_core::performance::perform(&r, &s).is_ok());
    assert!(ignd_core::performance::perform(
        &Params {
            wire_preload_m: 1.0e-4,
            ..r
        },
        &s
    )
    .is_ok());
    for bad in [
        Params {
            wire_gap_spread_m: 1.0e-5,
            ..r
        },
        Params {
            wire_sag_m: 1.0e-5,
            ..r
        },
        Params {
            wire_ends_on_head: true,
            ..r
        },
        Params {
            tension_modulation: 1.0e5,
            ..r
        },
        Params {
            stick_bending: true,
            ..r
        },
        Params {
            record_wires: true,
            ..r
        },
    ] {
        assert!(ignd_core::performance::perform(&bad, &s).is_err());
    }
    // 공기 없이 마이크를 달 수 없다.
    let plain = Params {
        seconds: 0.005,
        ..Params::default()
    };
    assert!(ignd_core::performance::perform_with_mics(&plain, &s, &MICS).is_err());
}

/// 막 손실이 클 때(격자 한계 근처의 σ1)도 막마다 다른 B1로 에너지 수지가 맞는다.
#[test]
fn research_energy_balance_with_strong_head_loss() {
    let (_, s) = f4_scenario();
    let p = Params {
        seconds: 0.03,
        record_energy: true,
        head_loss: Some((20.0, 8.0e-3)),
        ..research(0.03)
    };
    let o = ignd_core::performance::perform(&p, &s).unwrap();
    assert!(!o.diverged);
    assert!(o.max_step_increase < 1e-11, "{}", o.max_step_increase);
}

/// 작업 1-4: 마이크만 쓰는 경로(Dry 방사 생략)는 연타·전환이 있어도 마이크·와이어·레버 일이 비트 단위로 같고, Dry는 비어 있다.
#[test]
fn mics_only_path_matches_the_full_path_bit_for_bit() {
    use ignd_core::performance::{perform_mics_only, perform_with_mics};
    let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    let s = score(
        vec![hit(0.0, [0.0, 0.3], 5.0), hit(0.01, [0.2, 0.1], 2.0)],
        vec![Switch {
            time_s: 0.015,
            engaged: false,
        }],
    );
    let p = research(0.03);
    let full = perform_with_mics(&p, &s, &MICS).unwrap();
    let lean = perform_mics_only(&p, &s, &MICS).unwrap();
    assert!(!full.diverged && !lean.diverged);
    for m in 0..2 {
        assert!(bits(&full.mics[m]) == bits(&lean.mics[m]), "mic {m}");
    }
    assert!(bits(&full.wire_force) == bits(&lean.wire_force));
    assert!(bits(&full.strike_force) == bits(&lean.strike_force));
    assert_eq!(full.lever_work_j.to_bits(), lean.lever_work_j.to_bits());
    assert!(full.pressure.iter().any(|v| *v != 0.0));
    assert!(lean.pressure.is_empty() && lean.batter_pressure.is_empty());
    assert!(lean.resonant_pressure.is_empty());
}
