//! 여러 타격과 스트레이너 전환(G1). 막·공기·와이어의 물리는 `snare`와 같다.
//! 와이어는 한 타 솔버와 같은 `WireSet`(예압 자리에서 잰 변위)으로 풀고 양 끝이 레버를 따라 움직인다(끝이 한 일을 따로 센다).
use crate::collision::Law;
use crate::contact::TIP_CONTACT_RADIUS_M;
use crate::math::{cos, PI};
use crate::snare::{air_stiffness, setup_air, setup_heads, Heads, Membrane, Output, Params};
use crate::wires::{TensionForm, WireSet};
use std::sync::atomic::{AtomicBool, Ordering};

/// OFF에서 와이어가 막에서 떨어지는 거리 [m]
pub const LEVER_DROP_M: f64 = 0.01;
/// 레버가 움직이는 시간 [s] (1 − cos 곡선)
pub const LEVER_TIME_S: f64 = 0.15;

#[derive(Debug, Clone, Copy)]
pub struct Strike {
    pub time_s: f64,
    /// 반지름으로 나눈 타격점 [x, y]. x는 와이어 방향이다.
    pub position: [f64; 2],
    pub speed_m_s: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Switch {
    pub time_s: f64,
    pub engaged: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Performance {
    pub strikes: Vec<Strike>,
    pub switches: Vec<Switch>,
}

struct Stick {
    start: usize,
    speed: f64,
    disc: Vec<(usize, f64)>,
    disc_sq: f64,
    x: f64,
    xp: f64,
    xn: f64,
    x_free: f64,
    eta: f64,
    s_free: f64,
    force: f64,
    active: bool,
    retired: bool,
}

impl Stick {
    fn under(&self, z: &[f64]) -> f64 {
        let mut s = 0.0;
        for (q, v) in &self.disc {
            s += v * z[*q];
        }
        s
    }
}

/// 팁 원판의 노드별 가중치(합 1)와 가중치 제곱합
pub(crate) fn tip_disc(
    m: &Membrane,
    position: [f64; 2],
) -> Result<(Vec<(usize, f64)>, f64), String> {
    let tip = TIP_CONTACT_RADIUS_M / m.h;
    let cx = m.half as f64 * (1.0 + position[0]);
    let cy = m.half as f64 * (1.0 + position[1]);
    let mut disc: Vec<(usize, f64)> = Vec::new();
    for j in 0..m.n {
        for i in 0..m.n {
            let (dx, dy) = (i as f64 - cx, j as f64 - cy);
            if dx.abs() > tip + 1.0 || dy.abs() > tip + 1.0 {
                continue;
            }
            let mut hit = 0;
            for a in 0..16 {
                for b in 0..16 {
                    let x = dx + (f64::from(a) + 0.5) / 16.0 - 0.5;
                    let y = dy + (f64::from(b) + 0.5) / 16.0 - 0.5;
                    if x * x + y * y <= tip * tip {
                        hit += 1;
                    }
                }
            }
            if hit > 0 {
                let (s, e) = m.spans[j];
                if i < s || i >= e {
                    return Err("스틱 원판이 막 밖입니다".into());
                }
                disc.push((j * m.n + i, f64::from(hit)));
            }
        }
    }
    if disc.is_empty() {
        return Err("스틱 원판이 격자와 만나지 않습니다".into());
    }
    let mut total = 0.0;
    for (_, v) in &disc {
        total += v;
    }
    let mut disc_sq = 0.0;
    for (_, v) in &mut disc {
        *v /= total;
        disc_sq += *v * *v;
    }
    Ok((disc, disc_sq))
}

/// 전환 목록에서 시각 t의 결합 정도 g (0 = OFF, 1 = ON)
struct Lever {
    /// (시작 시각, 출발 값, 도착 값)
    ramps: Vec<(f64, f64, f64)>,
    initial: f64,
}

impl Lever {
    fn new(initial: bool, switches: &[Switch]) -> Self {
        let mut sorted: Vec<Switch> = switches.to_vec();
        sorted.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
        let mut lever = Lever {
            ramps: Vec::new(),
            initial: if initial { 1.0 } else { 0.0 },
        };
        for s in sorted {
            let from = lever.at(s.time_s);
            lever
                .ramps
                .push((s.time_s, from, if s.engaged { 1.0 } else { 0.0 }));
        }
        lever
    }

    fn at(&self, t: f64) -> f64 {
        let mut g = self.initial;
        for (start, from, to) in &self.ramps {
            if t >= *start {
                let x = ((t - start) / LEVER_TIME_S).min(1.0);
                g = from + (to - from) * (0.5 - 0.5 * cos(PI * x));
            }
        }
        g
    }
}

/// 솔버 중간 취소를 확인하는 간격 [스텝]. 프리셋(96 kHz, 3차원 공기) 한 스텝이 약 0.3 ms라 32스텝이면
/// 약 10 ms 안에 끊긴다. 확인은 Relaxed load 하나라 결과에 영향이 없다.
pub const CANCEL_CHECK_STEPS: usize = 32;
/// 취소된 솔버가 돌려주는 오류
pub const CANCELLED: &str = "취소됨";

/// `cancel`이 켜졌는지(`step`이 확인 간격일 때만 본다)
#[inline]
pub(crate) fn cancelled(cancel: Option<&AtomicBool>, step: usize) -> bool {
    step.is_multiple_of(CANCEL_CHECK_STEPS) && cancel.is_some_and(|c| c.load(Ordering::Relaxed))
}

pub fn perform(p: &Params, score: &Performance) -> Result<Output, String> {
    perform_with_mics(p, score, &[])
}

/// `perform_with_mics`(dry = 참) 또는 `perform_mics_only`(dry = 거짓)에 중간 취소를 더한 것.
/// `cancel`이 켜지면 `Err(CANCELLED)`를 돌려준다. None이면 두 함수와 비트까지 같다.
pub fn perform_cancellable(
    p: &Params,
    score: &Performance,
    mics: &[[f64; 3]],
    dry: bool,
    cancel: Option<&AtomicBool>,
) -> Result<Output, String> {
    run(p, score, mics, dry, cancel)
}

/// 연주 + 3차원 공기장의 마이크(`air_volume`이 있을 때). 마이크의 자리는 `simulate_with_mics`와 같다.
pub fn perform_with_mics(
    p: &Params,
    score: &Performance,
    mics: &[[f64; 3]],
) -> Result<Output, String> {
    run(p, score, mics, true, None)
}

/// `perform_with_mics`와 같되 Dry 음압(축상 방사)을 계산하지 않는다. `pressure`, `batter_pressure`,
/// `resonant_pressure`는 비어 있다. 마이크만 쓰는 연구용 프리셋의 낭비를 없앤다(마이크 값은 비트 단위로 같다).
pub fn perform_mics_only(
    p: &Params,
    score: &Performance,
    mics: &[[f64; 3]],
) -> Result<Output, String> {
    run(p, score, mics, false, None)
}

/// `dry`가 거짓이면 두 막의 방사를 건너뛴다(방사는 막·공기·와이어 상태를 바꾸지 않는다).
fn run(
    p: &Params,
    score: &Performance,
    mics: &[[f64; 3]],
    dry: bool,
    cancel: Option<&AtomicBool>,
) -> Result<Output, String> {
    if p.stick_bending
        || p.tension_modulation != 0.0
        || p.tension_headroom != 1.0
        || p.wire_extra != crate::snare::WireExtra::default()
        || p.record_wires
        || p.wire_sag_m != 0.0
        || p.wire_ends_on_head
        || p.gel.is_some()
    {
        return Err(
            "실험 옵션(스틱 굽힘, 장력 변조, 와이어 추가 물성·기록·처짐·끝 부착, 뮤트젤)은 연주에서 지원하지 않습니다"
                .into(),
        );
    }
    // 예압은 받는다: 정적 평형에서는 막 속도가 0이라 공기 압력도 0이고(한 타 솔버와 같은 시작), 통기구가 있는
    // 드럼이 평형에 이른 상태와 같다. 줄별 간격 편차는 아직 검증하지 않아 받지 않는다.
    if p.air_volume.is_some() && p.wire_gap_spread_m != 0.0 {
        return Err("3차원 공기에서는 줄별 간격 편차를 받지 않습니다".into());
    }
    let k = 1.0 / p.fs;
    let steps = (p.seconds * p.fs).round() as usize;
    let Heads {
        mut batter,
        mut resonant,
        b1b,
        b1r,
        extra_mass,
    } = setup_heads(p, k)?;
    let c2b = p.batter.tension_n_per_m / (p.batter.area_density_kg_m2 + extra_mass);
    let c2r = p.resonant.tension_n_per_m / (p.resonant.area_density_kg_m2 + extra_mass);

    let lever = Lever::new(p.strainer_on, &score.switches);
    let wires_exist = p.strainer_on || score.switches.iter().any(|s| s.engaged);
    // 와이어: 한 타 솔버와 같은 `WireSet`(아랫막 격자의 한 행에 한 줄)
    let strands = if wires_exist { p.wire.count } else { 0 };
    let mut wires = WireSet::new(p, &resonant, strands, k)?;
    let wcell = wires.wcell;
    let law_s = Law(p.contact_stiffness);
    // 와이어 변위는 한 타 솔버와 같이 예압 자리(절대 위치 −예압)에서 잰다. 접촉 간격은 막 − 와이어 + 예압.
    // 같은 좌표라야 단타가 한 타 솔버와 비트 단위로 같다(절대 좌표는 반올림이 달라 예압에서 어긋났다).
    // 줄 t의 끝 위치: 레버가 떨어뜨린 거리
    let end = |g: f64| LEVER_DROP_M * (1.0 - g);
    let g0 = lever.at(0.0);
    wires.wp.fill(end(g0));
    wires.ww = wires.wp.clone();
    wires.wx = wires.wp.clone();

    let mut static_dv = 0.0;
    let mut static_energy = 0.0;
    if strands > 0 && g0 == 1.0 && wires.has_gap() {
        static_dv = wires.settle(&mut resonant, p.fs, k)?;
        static_energy = resonant.kinetic_and_potential(c2r, b1r, k);
        wires.add_energy(&mut static_energy, &resonant, k, TensionForm::MovingEnds);
        resonant.un.fill(0.0);
    }

    let mass = p.stick_mass_kg;
    let gs = k * k / mass;
    let mut sticks: Vec<Stick> = Vec::new();
    let mut injected_total = 0.0;
    for s in &score.strikes {
        if !(s.time_s.is_finite() && s.time_s >= 0.0) {
            return Err(format!("타격 시각이 잘못됐습니다: {}", s.time_s));
        }
        let (disc, disc_sq) = tip_disc(&batter, s.position)?;
        injected_total += 0.5 * mass * s.speed_m_s * s.speed_m_s;
        sticks.push(Stick {
            start: (s.time_s * p.fs).round() as usize,
            speed: s.speed_m_s,
            disc,
            disc_sq,
            x: 0.0,
            xp: 0.0,
            xn: 0.0,
            x_free: 0.0,
            eta: 0.0,
            s_free: 0.0,
            force: 0.0,
            active: false,
            retired: false,
        });
    }
    let scale = injected_total.max(1e-30);
    let uniform = p.air && !p.air_volume.is_some_and(|a| a.inside);
    let air = if uniform { air_stiffness(p) } else { 0.0 };
    let (mut volume_air, mic_cells) = setup_air(p, &batter, &resonant, k, 0.0, mics)?;
    let dry_len = if dry { steps } else { 0 };
    let mut out = Output {
        pressure: vec![0.0; dry_len],
        batter_pressure: vec![0.0; dry_len],
        resonant_pressure: vec![0.0; dry_len],
        batter_nodes: batter.nodes(),
        resonant_nodes: resonant.nodes(),
        contact_points: wires.wn * strands,
        mics: vec![Vec::with_capacity(steps); mics.len()],
        ..Default::default()
    };
    let (mut drift, mut increase) = (0.0f64, 0.0f64);
    let mut lever_work = 0.0;
    let mut gone = 0.0; // 물러난 스틱의 운동에너지
    let mut injected = 0.0;
    let mut previous = static_energy;
    // 이번 스텝에 접촉 중인 스틱(스텝마다 새로 할당하지 않는다)
    let mut live: Vec<usize> = Vec::with_capacity(sticks.len());

    for step in 0..steps {
        if cancelled(cancel, step) {
            return Err(CANCELLED.into());
        }
        // 이번 스텝에 시작하는 타격
        for s in sticks.iter_mut().filter(|s| s.start == step) {
            let now = s.under(&batter.u);
            let before = s.under(&batter.up);
            // 막이 움직이는 중이면 이전 스텝에도 겹치지 않게 시작점을 잡는다.
            let x = now.min(before + k * s.speed);
            s.x = x;
            s.xp = x - k * s.speed;
            s.active = true;
            injected += 0.5 * mass * s.speed * s.speed;
            previous += 0.5 * mass * s.speed * s.speed;
        }
        batter.predict();
        resonant.predict();
        let dv = batter.volume - resonant.volume - static_dv;
        let pressure = air * dv;
        if air != 0.0 {
            batter.push_uniform(-pressure * batter.h * batter.h);
            resonant.push_uniform(pressure * resonant.h * resonant.h);
        }
        if let Some(a) = &volume_air {
            let (bg, rg) = (batter.gain, resonant.gain);
            a.push((&mut batter.un, bg), (&mut resonant.un, rg));
        }
        // 와이어: 끝점은 레버를 따라 움직인다.
        let g_next = lever.at((step + 1) as f64 * k);
        wires.advance();
        let edge = end(g_next);
        let (stride, wn) = (wires.stride, wires.wn);
        for t in 0..wires.strands {
            let (r, lam) = (t * stride, wires.wlam[t]);
            for (i, nb) in [(r, r + 1), (r + wn + 1, r + wn)] {
                // 끝이 한 일: (T/h)·(z_b⁺ − z_b⁻)/2·(z_b − z_이웃)
                let moved = 0.5 * (edge - wires.wp[i]);
                lever_work += lam * wcell / (k * k) * moved * (wires.ww[i] - wires.ww[nb]);
                wires.wx[i] = edge;
            }
        }
        // 스틱들(윗막)
        live.clear();
        for (i, s) in sticks.iter_mut().enumerate() {
            if s.active && !s.retired {
                s.x_free = 2.0 * s.x - s.xp;
                s.eta = s.xp - s.under(&batter.up);
                s.s_free = s.x_free - s.under(&batter.un) - s.eta;
                s.force = 0.0;
                live.push(i);
            }
        }
        let mut overlap = false;
        for a in 0..live.len() {
            for b in a + 1..live.len() {
                let (da, db) = (&sticks[live[a]].disc, &sticks[live[b]].disc);
                if da.iter().any(|(q, _)| db.iter().any(|(r, _)| q == r)) {
                    overlap = true;
                }
            }
        }
        if overlap {
            for _ in 0..500 {
                let mut change = 0.0f64;
                let mut top = 0.0f64;
                for a in 0..live.len() {
                    let mut s_free = sticks[live[a]].s_free;
                    for b in 0..live.len() {
                        if a != b {
                            let cross = cross_gain(&sticks[live[a]], &sticks[live[b]], batter.gain);
                            s_free -= cross * sticks[live[b]].force;
                        }
                    }
                    let s = &sticks[live[a]];
                    let f = law_s.solve(s.eta, s_free, batter.gain * s.disc_sq + gs);
                    change = change.max((f - s.force).abs());
                    top = top.max(f.abs());
                    sticks[live[a]].force = f;
                }
                if change <= 1e-15 * top {
                    break;
                }
            }
        } else {
            for &i in &live {
                let s = &sticks[i];
                let f = law_s.solve(s.eta, s.s_free, batter.gain * s.disc_sq + gs);
                sticks[i].force = f;
            }
        }
        let mut force_total = 0.0;
        for &i in &live {
            let f = sticks[i].force;
            for (q, v) in &sticks[i].disc {
                batter.un[*q] += batter.gain * v * f;
            }
            let s = &mut sticks[i];
            s.xn = s.x_free - gs * f;
            force_total += f;
        }
        out.strike_force.push(force_total);
        // 와이어(아랫막): 노드마다 독립인 스칼라 식
        let wire_total = wires.contact(
            &mut resonant,
            0.0,
            k,
            None,
            &mut out.wire_contacts,
            &mut out.peak_wire_force,
        )?;
        if let Some(a) = &mut volume_air {
            a.advance((&batter.u, &batter.un), (&resonant.u, &resonant.un));
            for (m, o) in mic_cells.iter().zip(&mut out.mics) {
                o.push(a.pressure_at(m));
            }
        }
        out.wire_force.push(wire_total);

        if p.record_energy {
            let mut e = batter.kinetic_and_potential(c2b, b1b, k)
                + resonant.kinetic_and_potential(c2r, b1r, k)
                + gone;
            if let Some(a) = &volume_air {
                e += a.energy();
            }
            let dv_new = batter.node_sum(&batter.un) - resonant.node_sum(&resonant.un) - static_dv;
            e += 0.5 * air * dv * dv_new;
            wires.add_energy(&mut e, &resonant, k, TensionForm::MovingEnds);
            for &i in &live {
                let s = &sticks[i];
                let v = (s.xn - s.x) / k;
                e += 0.5 * mass * v * v
                    + 0.5
                        * (law_s.potential(s.xn - s.under(&batter.un))
                            + law_s.potential(s.x - s.under(&batter.u)));
            }
            if !e.is_finite() {
                out.diverged = true;
            }
            let expected = static_energy + injected + lever_work;
            drift = drift.max(((e - expected) / scale).abs());
            increase = increase.max((e - previous - (lever_work - out.lever_work_j)) / scale);
            out.lever_work_j = lever_work;
            previous = e;
        }

        batter.advance();
        resonant.advance();
        wires.rotate();
        for &i in &live {
            let s = &mut sticks[i];
            s.xp = s.x;
            s.x = s.xn;
        }
        for s in sticks.iter_mut().filter(|s| s.active && !s.retired) {
            // 위로 튀어 나가 5 mm 넘게 떨어진 스틱은 물러난 것으로 본다.
            if s.x < s.xp && s.force == 0.0 && s.x < s.under(&batter.u) - 0.005 {
                let v = (s.x - s.xp) / k;
                gone += 0.5 * mass * v * v;
                s.retired = true;
            }
        }

        if dry {
            batter.radiate(step, k, &mut out.batter_pressure);
            resonant.radiate(step, k, &mut out.resonant_pressure);
        }
        out.batter_volume.push(batter.volume);
        out.resonant_volume.push(resonant.volume);
        if !batter.volume.is_finite() || batter.volume.abs() > 1e3 {
            out.diverged = true;
        }
        if out.diverged {
            break;
        }
    }
    for i in 0..dry_len {
        out.pressure[i] = out.batter_pressure[i] + out.resonant_pressure[i];
    }
    out.lever_work_j = lever_work;
    out.energy_drift = drift;
    out.max_step_increase = increase;
    Ok(out)
}

/// 두 팁 사이의 교차 유연도: 한쪽 힘 1 N이 다른 쪽 팁 아래의 막을 움직이는 양
fn cross_gain(a: &Stick, b: &Stick, gain: f64) -> f64 {
    let mut s = 0.0;
    for (q, v) in &a.disc {
        for (r, u) in &b.disc {
            if q == r {
                s += v * u;
            }
        }
    }
    gain * s
}
