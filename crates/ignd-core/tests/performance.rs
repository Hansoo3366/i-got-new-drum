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
    for strainer_on in [true, false] {
        let p = Params {
            seconds: 0.03,
            strainer_on,
            ..Params::default()
        };
        let a = simulate(&p).unwrap();
        let b = run(&p, &score(vec![hit(0.0, [0.0, 0.3], 5.0)], vec![]));
        let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        assert!(bits(&a.pressure) == bits(&b.pressure), "ON={strainer_on}");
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
