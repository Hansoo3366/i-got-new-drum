#![allow(clippy::needless_range_loop)] // 여러 배열을 같은 색인으로 훑는 수치 루프

//! 후보 ③ 에너지 보존형 2D FDTD(명시적 도약 격자 + 노드별 암시적 충돌).
//!
//! 와이어 노드를 막의 한 행과 같은 x에 둔다. 명시적 격자에서는 힘이 한 스텝 안에서
//! 자기 노드에만 영향을 주므로 충돌이 노드마다 독립된 스칼라 식이 된다.
//! 힘은 (V(η_{n+1}) - V(η_{n-1}))/(η_{n+1} - η_{n-1})이라 무감쇠에서 이산 에너지가 보존된다.
use crate::common::*;
use ignd_core::contact::{STICK_EFFECTIVE_MASS_KG, TIP_CONTACT_RADIUS_M};
use ignd_core::math::sqrt;
use ignd_core::membrane::{DAMPING_B0, DAMPING_B1};

pub fn run(case: &Case) -> Outcome {
    let ins = instrument();
    let k = 1.0 / case.fs;
    let c2 = ins.tension_n_per_m / ins.area_density_kg_m2;
    let (b0, b1) = if case.damping {
        (DAMPING_B0, DAMPING_B1)
    } else {
        (0.0, 0.0)
    };
    let wire_b = if case.damping { WIRE_DAMPING } else { 0.0 };
    // 안정 조건 k²c²λ/4 + k·B1·c²λ ≤ 1, λ_max = 8/h². 감쇠 유무와 무관하게 같은 격자를 쓴다.
    let h_min = sqrt(c2 * k * k * (2.0 + 8.0 * DAMPING_B1 / k));
    let half = (ins.radius_m / (h_min * 1.001)).floor() as usize;
    let h = ins.radius_m / half as f64;
    let n = 2 * half + 1;
    let inside = |i: usize, j: usize| {
        let (a, b) = (i as f64 - half as f64, j as f64 - half as f64);
        a * a + b * b < (half * half) as f64
    };
    // 행마다 내부 구간 [a, b). 원이라 연속이다.
    let spans: Vec<(usize, usize)> = (0..n)
        .map(|j| {
            let a = (0..n).find(|i| inside(*i, j)).unwrap_or(0);
            let b = (0..n).rev().find(|i| inside(*i, j)).map_or(0, |i| i + 1);
            (a, b)
        })
        .collect();
    let nodes: usize = spans.iter().map(|(a, b)| b - a).sum();
    let cell = ins.area_density_kg_m2 * h * h;

    let mut up = vec![0.0; n * n];
    let mut u = vec![0.0; n * n];
    let mut un = vec![0.0; n * n];

    // 와이어 노드
    let reach = if case.wire {
        (0.5 * WIRE_LENGTH / h).floor() as usize
    } else {
        0
    };
    let wn = if case.wire { 2 * reach - 1 } else { 0 };
    let strands = if case.wire { case.wires } else { 0 };
    let stride = wn + 2;
    // 와이어 한 줄이 막 격자의 한 행에 놓인다. 1줄이면 가운데 행이다.
    let wire_row = |t: usize| half + t - strands / 2;
    let wire_col = |i: usize| half + 1 + i - reach;
    let (mut wp, mut w, mut wx) = (
        vec![0.0; stride * strands],
        vec![0.0; stride * strands],
        vec![0.0; stride * strands],
    );
    let wcell = WIRE_DENSITY * h;
    let wlam = case.wire_tension / WIRE_DENSITY * k * k / (h * h);
    // 와이어 격자의 CFL 조건(현의 파속 ≤ h/k). 넘으면 발산하므로 계산 전에 막는다.
    assert!(
        wlam <= 1.0,
        "와이어 CFL 위반: 현의 파속이 h/k를 넘습니다 (λ² = {wlam})"
    );

    // 스틱 팁 원판을 격자에 나눠 싣는다. 칸마다 부분 표본 16×16의 원판 안 비율이 가중치다.
    let tip = TIP_CONTACT_RADIUS_M / h;
    let cy = half as f64 + STRIKE_RHO * half as f64;
    let mut disc: Vec<(usize, f64)> = Vec::new();
    for j in 0..n {
        for i in 0..n {
            let (dx, dy) = (i as f64 - half as f64, j as f64 - cy);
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
                disc.push((j * n + i, f64::from(hit)));
            }
        }
    }
    // 스틱과 와이어가 같은 노드를 누르면 노드마다 독립인 스칼라 풀이가 성립하지 않는다.
    for (p, _) in &disc {
        for t in 0..strands {
            assert_ne!(p / n, wire_row(t), "스틱 원판이 와이어 행과 겹칩니다");
        }
    }
    let mut total = 0.0;
    for (_, w) in &disc {
        total += w;
    }
    let mut disc_sq = 0.0;
    for (_, w) in &mut disc {
        *w /= total;
        disc_sq += *w * *w;
    }
    let under_tip = |z: &[f64]| {
        let mut s = 0.0;
        for (p, w) in &disc {
            s += w * z[*p];
        }
        s
    };
    let mass = STICK_EFFECTIVE_MASS_KG;
    if strands > 0 && case.preload_m != 0.0 {
        // 정적 평형: 강한 감쇠를 걸어 정지할 때까지 같은 격자·같은 접촉식을 돌린다(스틱 없음).
        // 이산 기울기 힘은 정지 상태에서 V'(η)와 같으므로 본 계산의 평형과 일치한다.
        let (bm, bw) = (1500.0, 400.0);
        let am = 1.0 / (1.0 + bm * k);
        let aw = 1.0 / (1.0 + bw * k);
        let lam_r = c2 * k * k / (h * h);
        let (gmr, gwr) = (am * k * k / cell, aw * k * k / wcell);
        let law = Law::wire(case, h);
        let mut settled = false;
        for _ in 0..(2.0 * case.fs) as usize {
            let mut speed_max = 0.0f64;
            for j in 1..n - 1 {
                let (s, e) = spans[j];
                for p in j * n + s..j * n + e {
                    let lu = u[p - 1] + u[p + 1] + u[p - n] + u[p + n] - 4.0 * u[p];
                    un[p] = am * (2.0 * u[p] - (1.0 - bm * k) * up[p] + lam_r * lu);
                }
            }
            for t in 0..strands {
                let r = t * stride;
                for i in r + 1..=r + wn {
                    let lw = w[i - 1] + w[i + 1] - 2.0 * w[i];
                    wx[i] = aw * (2.0 * w[i] - (1.0 - bw * k) * wp[i] + wlam * lw);
                }
                for c in 1..=wn {
                    let i = r + c;
                    let node = wire_row(t) * n + wire_col(c - 1);
                    let ep = up[node] - wp[i] + case.preload_m;
                    let s = un[node] - wx[i] + case.preload_m - ep;
                    let f = law.solve(ep, s, gmr + gwr);
                    un[node] -= gmr * f;
                    wx[i] += gwr * f;
                    speed_max = speed_max.max((wx[i] - w[i]).abs() / k);
                }
            }
            for p in 0..un.len() {
                speed_max = speed_max.max((un[p] - u[p]).abs() / k);
            }
            std::mem::swap(&mut up, &mut u);
            std::mem::swap(&mut u, &mut un);
            std::mem::swap(&mut wp, &mut w);
            std::mem::swap(&mut w, &mut wx);
            if speed_max < 1e-9 {
                settled = true;
                break;
            }
        }
        assert!(settled, "예압의 정적 평형이 2 s 안에 수렴하지 않았습니다");
        // 속도 0으로 시작한다.
        up.copy_from_slice(&u);
        wp.copy_from_slice(&w);
        un.fill(0.0);
        wx.fill(0.0);
    }
    let start = under_tip(&u);
    let (mut xp, mut x) = (start - k * case.speed, start);
    // 첫 스텝: 막·와이어는 정지, 스틱만 속도를 가진다.

    let a = 1.0 / (1.0 + b0 * k);
    let lam = c2 * k * k / (h * h);
    let dam = 2.0 * b1 * c2 * k / (h * h);
    let gm = a * k * k / cell;
    let gw = k * k / wcell / (1.0 + wire_b * k);
    let gs = k * k / mass;
    let law_w = Law::wire(case, h);
    let law_s = Law::stick();

    let mut out = Outcome {
        nodes,
        contact_points: wn * strands,
        ..Default::default()
    };
    // 와이어 양 끝은 0에 고정이고, 예압만큼 접촉 간격이 줄어 있다.
    let energy = |u: &[f64], un: &[f64], w: &[f64], wx: &[f64], x: f64, xn: f64| {
        // 이산 에너지. 감쇠항의 보정(-½kB1c²Q(δt-u))까지 넣어야 비증가가 성립한다.
        let (mut kin, mut pot, mut cor) = (0.0, 0.0, 0.0);
        for j in 1..n - 1 {
            let (s, e) = spans[j];
            for p in j * n + s..j * n + e {
                let v = (un[p] - u[p]) / k;
                kin += 0.5 * v * v;
                let lap = |z: &[f64]| 4.0 * z[p] - z[p - 1] - z[p + 1] - z[p - n] - z[p + n];
                let (ln, lo) = (lap(un), lap(u));
                pot += 0.5 * c2 / (h * h) * u[p] * ln;
                cor -= 0.5 * k * b1 * c2 / (h * h) * v * (ln - lo) / k;
            }
        }
        let mut e = cell * (kin + pot + cor);
        for t in 0..strands {
            for c in 1..=wn {
                let i = t * stride + c;
                let v = (wx[i] - w[i]) / k;
                let lap = 2.0 * wx[i] - wx[i - 1] - wx[i + 1];
                e += wcell * (0.5 * v * v) + 0.5 * case.wire_tension / h * w[i] * lap;
                let node = wire_row(t) * n + wire_col(c - 1);
                let gap = |a: f64, b: f64| law_w.potential(a - b + case.preload_m);
                e += 0.5 * (gap(un[node], wx[i]) + gap(u[node], w[i]));
            }
        }
        let v = (xn - x) / k;
        e + 0.5 * mass * v * v
            + 0.5 * (law_s.potential(xn - under_tip(un)) + law_s.potential(x - under_tip(u)))
    };
    let static_energy = if case.preload_m == 0.0 {
        0.0
    } else {
        energy(&u, &u, &w, &w, start, start)
    };
    let mut meter = EnergyMeter::new(case.speed, static_energy);
    let mut sums = [0.0; 2];
    if case.preload_m != 0.0 {
        // 정지 상태에서 시작하므로 첫 가속도가 0이 되도록 부피 합을 맞춘다.
        let mut sum = 0.0;
        for v in &u {
            sum += v;
        }
        sums = [sum, sum];
    }

    for step in 0..case.steps() {
        for j in 1..n - 1 {
            let (s, e) = spans[j];
            if e <= s {
                continue;
            }
            let len = e - s;
            let r = j * n + s;
            let (uc, ul, ur) = (
                &u[r..r + len],
                &u[r - 1..r - 1 + len],
                &u[r + 1..r + 1 + len],
            );
            let (ud, uu) = (&u[r - n..r - n + len], &u[r + n..r + n + len]);
            let (pc, pl, pr) = (
                &up[r..r + len],
                &up[r - 1..r - 1 + len],
                &up[r + 1..r + 1 + len],
            );
            let (pd, pu) = (&up[r - n..r - n + len], &up[r + n..r + n + len]);
            let o = &mut un[r..r + len];
            for i in 0..len {
                let lu = ul[i] + ur[i] + ud[i] + uu[i] - 4.0 * uc[i];
                let lp = pl[i] + pr[i] + pd[i] + pu[i] - 4.0 * pc[i];
                o[i] = a * (2.0 * uc[i] - (1.0 - b0 * k) * pc[i] + lam * lu + dam * (lu - lp));
            }
        }
        for t in 0..strands {
            let r = t * stride;
            for i in r + 1..=r + wn {
                let lw = w[i - 1] + w[i + 1] - 2.0 * w[i];
                wx[i] = (2.0 * w[i] - (1.0 - wire_b * k) * wp[i] + wlam * lw) / (1.0 + wire_b * k);
            }
        }
        // 스틱
        let x_free = 2.0 * x - xp;
        let eta_p = xp - under_tip(&up);
        let s_free = x_free - under_tip(&un) - eta_p;
        let fs = law_s.solve(eta_p, s_free, gm * disc_sq + gs);
        for (p, w) in &disc {
            un[*p] += gm * w * fs;
        }
        let xn = x_free - gs * fs;
        // 와이어 노드마다 독립된 스칼라 충돌
        for t in 0..strands {
            let r = t * stride;
            let row = wire_row(t) * n;
            for c in 1..=wn {
                let i = r + c;
                let node = row + wire_col(c - 1);
                let ep = up[node] - wp[i] + case.preload_m;
                let s = un[node] - wx[i] + case.preload_m - ep;
                let f = law_w.solve(ep, s, gm + gw);
                if f != 0.0 {
                    un[node] -= gm * f;
                    wx[i] += gw * f;
                    out.wire_contacts += 1;
                    out.peak_wire_force = out.peak_wire_force.max(f);
                }
            }
        }

        if case.record_energy {
            meter.add(energy(&u, &un, &w, &wx, x, xn));
        }
        std::mem::swap(&mut up, &mut u);
        std::mem::swap(&mut u, &mut un);
        std::mem::swap(&mut wp, &mut w);
        std::mem::swap(&mut w, &mut wx);
        xp = x;
        x = xn;

        // 8레인으로 나눠 더한 뒤 고정 순서로 접는다(결정론 유지, 벡터화 가능).
        let mut lanes = [0.0f64; 8];
        for (j, (s, e)) in spans.iter().enumerate() {
            let row = &u[j * n + s..j * n + e];
            let (chunks, rest) = row.as_chunks::<8>();
            for c in chunks {
                for (l, v) in lanes.iter_mut().zip(c) {
                    *l += v;
                }
            }
            for v in rest {
                lanes[0] += v;
            }
        }
        let mut sum = 0.0;
        for l in lanes {
            sum += l;
        }
        let acc = (sum - 2.0 * sums[0] + sums[1]) * h * h / (k * k);
        sums = [sum, sums[0]];
        out.pressure.push(if step < 1 {
            0.0
        } else {
            acc * radiation_gain()
        });
        if !acc.is_finite() || acc.abs() > 1e12 {
            out.diverged = true;
            break;
        }
    }
    out.energy_drift = meter.drift;
    out.max_step_increase = meter.increase;
    out
}
