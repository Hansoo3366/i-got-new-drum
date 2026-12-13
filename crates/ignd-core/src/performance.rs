//! 여러 타격과 스트레이너 전환(G1). 막·공기·와이어의 물리는 `snare`와 같다.
//! 와이어는 절대 좌표 z로 풀고 양 끝이 레버를 따라 움직인다(끝이 한 일을 따로 센다).
use crate::collision::Law;
use crate::contact::TIP_CONTACT_RADIUS_M;
use crate::math::{cos, PI};
use crate::snare::{air_stiffness, setup_air, setup_heads, Heads, Membrane, Output, Params};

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
fn tip_disc(m: &Membrane, position: [f64; 2]) -> Result<(Vec<(usize, f64)>, f64), String> {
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

pub fn perform(p: &Params, score: &Performance) -> Result<Output, String> {
    perform_with_mics(p, score, &[])
}

/// 연주 + 3차원 공기장의 마이크(`air_volume`이 있을 때). 마이크의 자리는 `simulate_with_mics`와 같다.
pub fn perform_with_mics(
    p: &Params,
    score: &Performance,
    mics: &[[f64; 3]],
) -> Result<Output, String> {
    run(p, score, mics, true)
}

/// `perform_with_mics`와 같되 Dry 음압(축상 방사)을 계산하지 않는다. `pressure`, `batter_pressure`,
/// `resonant_pressure`는 비어 있다. 마이크만 쓰는 연구용 프리셋의 낭비를 없앤다(마이크 값은 비트 단위로 같다).
pub fn perform_mics_only(
    p: &Params,
    score: &Performance,
    mics: &[[f64; 3]],
) -> Result<Output, String> {
    run(p, score, mics, false)
}

/// `dry`가 거짓이면 두 막의 방사를 건너뛴다(방사는 막·공기·와이어 상태를 바꾸지 않는다).
fn run(p: &Params, score: &Performance, mics: &[[f64; 3]], dry: bool) -> Result<Output, String> {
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
    let w = &p.wire;
    let (h, n, half) = (resonant.h, resonant.n, resonant.half);
    let strands = if wires_exist { w.count } else { 0 };
    let reach = (0.5 * w.length_m / h).floor() as usize;
    if strands > 0 && (reach < 2 || reach > half || strands / 2 > half / 2) {
        return Err("와이어가 막 격자에 들어가지 않습니다".into());
    }
    let wn = if strands > 0 { 2 * reach - 1 } else { 0 };
    let stride = wn + 2;
    let row_of = |t: usize| half + t - strands / 2;
    let col_of = |i: usize| half + 1 + i - reach;
    for t in 0..strands {
        let (s, e) = resonant.spans[row_of(t)];
        if col_of(0) < s || col_of(wn - 1) >= e {
            return Err("와이어가 막 밖으로 나갑니다".into());
        }
    }
    let wb = if p.damping { w.damping_per_s * k } else { 0.0 };
    let sequence = |t: usize, ratio: f64| {
        let x = (t as f64 + 1.0) * ratio;
        2.0 * (x - x.floor()) - 1.0
    };
    let preload: Vec<f64> = (0..strands)
        .map(|t| p.wire_preload_m + p.wire_gap_spread_m * sequence(t, 0.618_033_988_749_894_9))
        .collect();
    let wlam: Vec<f64> = (0..strands)
        .map(|t| {
            let tension =
                w.tension_n * (1.0 + p.wire_tension_spread * sequence(t, 0.754_877_666_246_692_8));
            tension / w.density_kg_m * k * k / (h * h)
        })
        .collect();
    if wlam.iter().any(|l| *l > 1.0) {
        return Err("와이어 CFL 위반: 장력이 너무 크거나 선밀도가 너무 작습니다".into());
    }
    let wcell = w.density_kg_m * h;
    let gw = k * k / wcell / (1.0 + wb);
    let law_w = Law(w.stiffness_line * h);
    let law_s = Law(p.contact_stiffness);
    // 와이어 변위는 한 타 솔버와 같이 예압 자리(절대 위치 −예압)에서 잰다. 접촉 간격은 막 − 와이어 + 예압.
    // 같은 좌표라야 단타가 한 타 솔버와 비트 단위로 같다(절대 좌표는 반올림이 달라 예압에서 어긋났다).
    // 줄 t의 끝 위치: 레버가 떨어뜨린 거리
    let end = |g: f64| LEVER_DROP_M * (1.0 - g);
    let g0 = lever.at(0.0);
    let mut wp = vec![0.0; stride * strands];
    for t in 0..strands {
        for c in 0..stride {
            wp[t * stride + c] = end(g0);
        }
    }
    let mut ww = wp.clone();
    let mut wx = wp.clone();

    let mut static_dv = 0.0;
    let mut static_energy = 0.0;
    if strands > 0 && g0 == 1.0 && preload.iter().any(|d| *d != 0.0) {
        relax(
            &mut resonant,
            &mut wp,
            &mut ww,
            &mut wx,
            &wlam,
            &preload,
            p.fs,
            k,
            wcell,
            &law_w,
            stride,
            wn,
            &row_of,
            &col_of,
        )?;
        resonant.up.copy_from_slice(&resonant.u);
        wp.copy_from_slice(&ww);
        wx.copy_from_slice(&ww);
        resonant.volume = resonant.node_sum(&resonant.u);
        resonant.volume_prev = resonant.volume;
        static_dv = -resonant.volume;
        resonant.prime_rings();
        resonant.un.copy_from_slice(&resonant.u);
        static_energy = resonant.kinetic_and_potential(c2r, b1r, k);
        for t in 0..strands {
            for c in 0..=wn {
                let i = t * stride + c;
                let d = ww[i + 1] - ww[i];
                static_energy += 0.5 * wlam[t] * wcell / (k * k) * d * d;
            }
            for c in 1..=wn {
                let node = row_of(t) * n + col_of(c - 1);
                static_energy +=
                    law_w.potential(resonant.u[node] - ww[t * stride + c] + preload[t]);
            }
        }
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
        contact_points: wn * strands,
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
        for (t, lam) in wlam.iter().enumerate() {
            let r = t * stride;
            let edge = end(g_next);
            for i in r + 1..=r + wn {
                let lw = ww[i - 1] + ww[i + 1] - 2.0 * ww[i];
                wx[i] = (2.0 * ww[i] - (1.0 - wb) * wp[i] + lam * lw) / (1.0 + wb);
            }
            for (i, nb) in [(r, r + 1), (r + wn + 1, r + wn)] {
                // 끝이 한 일: (T/h)·(z_b⁺ − z_b⁻)/2·(z_b − z_이웃)
                let moved = 0.5 * (edge - wp[i]);
                lever_work += lam * wcell / (k * k) * moved * (ww[i] - ww[nb]);
                wx[i] = edge;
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
        let mut wire_total = 0.0;
        for (t, &gap) in preload.iter().enumerate() {
            let r = t * stride;
            let row = row_of(t) * n;
            for c in 1..=wn {
                let i = r + c;
                let node = row + col_of(c - 1);
                let e = resonant.up[node] - wp[i] + gap;
                let s = resonant.un[node] - wx[i] + gap - e;
                let f = law_w.solve(e, s, resonant.gain + gw);
                if f != 0.0 {
                    resonant.un[node] -= resonant.gain * f;
                    wx[i] += gw * f;
                    wire_total += f;
                    out.wire_contacts += 1;
                    out.peak_wire_force = out.peak_wire_force.max(f);
                }
            }
        }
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
            for (t, lam) in wlam.iter().enumerate() {
                let r = t * stride;
                for i in r..=r + wn {
                    e += 0.5 * lam * wcell / (k * k) * (wx[i + 1] - wx[i]) * (ww[i + 1] - ww[i]);
                }
                for c in 1..=wn {
                    let i = r + c;
                    let v = (wx[i] - ww[i]) / k;
                    e += wcell * 0.5 * v * v;
                    let node = row_of(t) * n + col_of(c - 1);
                    e += 0.5
                        * (law_w.potential(resonant.un[node] - wx[i] + preload[t])
                            + law_w.potential(resonant.u[node] - ww[i] + preload[t]));
                }
            }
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
        std::mem::swap(&mut wp, &mut ww);
        std::mem::swap(&mut ww, &mut wx);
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

/// 강한 감쇠로 정지할 때까지 이완해 정적 평형을 찾는다. 끝점은 wp의 끝 값(고정)이다.
#[allow(clippy::too_many_arguments)]
fn relax(
    resonant: &mut Membrane,
    wp: &mut Vec<f64>,
    ww: &mut Vec<f64>,
    wx: &mut Vec<f64>,
    wlam: &[f64],
    preload: &[f64],
    fs: f64,
    k: f64,
    wcell: f64,
    law_w: &Law,
    stride: usize,
    wn: usize,
    row_of: &dyn Fn(usize) -> usize,
    col_of: &dyn Fn(usize) -> usize,
) -> Result<(), String> {
    let n = resonant.n;
    let (bm, bw) = (1500.0, 400.0);
    let (am, aw) = (1.0 / (1.0 + bm * k), 1.0 / (1.0 + bw * k));
    let lam_r = resonant.lam;
    let (gmr, gwr) = (am * k * k / resonant.cell, aw * k * k / wcell);
    for _ in 0..(3.0 * fs) as usize {
        let mut speed_max = 0.0f64;
        for j in 1..n - 1 {
            let (s, e) = resonant.spans[j];
            for q in j * n + s..j * n + e {
                let lu =
                    resonant.u[q - 1] + resonant.u[q + 1] + resonant.u[q - n] + resonant.u[q + n]
                        - 4.0 * resonant.u[q];
                resonant.un[q] =
                    am * (2.0 * resonant.u[q] - (1.0 - bm * k) * resonant.up[q] + lam_r * lu);
            }
        }
        for (t, lam) in wlam.iter().enumerate() {
            let r = t * stride;
            for i in r + 1..=r + wn {
                let lw = ww[i - 1] + ww[i + 1] - 2.0 * ww[i];
                wx[i] = aw * (2.0 * ww[i] - (1.0 - bw * k) * wp[i] + lam * lw);
            }
            wx[r] = ww[r];
            wx[r + wn + 1] = ww[r + wn + 1];
            for c in 1..=wn {
                let i = r + c;
                let node = row_of(t) * n + col_of(c - 1);
                let e = resonant.up[node] - wp[i] + preload[t];
                let s = resonant.un[node] - wx[i] + preload[t] - e;
                let f = law_w.solve(e, s, gmr + gwr);
                resonant.un[node] -= gmr * f;
                wx[i] += gwr * f;
                speed_max = speed_max.max((wx[i] - ww[i]).abs() / k);
            }
        }
        for q in 0..resonant.un.len() {
            speed_max = speed_max.max((resonant.un[q] - resonant.u[q]).abs() / k);
        }
        std::mem::swap(&mut resonant.up, &mut resonant.u);
        std::mem::swap(&mut resonant.u, &mut resonant.un);
        std::mem::swap(wp, ww);
        std::mem::swap(ww, wx);
        if speed_max < 1e-9 {
            return Ok(());
        }
    }
    Err("예압의 정적 평형이 3 s 안에 수렴하지 않았습니다".into())
}
