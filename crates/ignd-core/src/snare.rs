//! G1: 두 막(윗막·아랫막) + 균일 압력 공기 공동 + 아랫막에 닿는 와이어. 에너지 보존형 2D FDTD.
//!
//! 좌표: 아래쪽이 +. 윗막이 +로 내려가면 공동 부피가 줄고(압력 상승), 아랫막이 +로 내려가면 는다.
//! 공기는 p = K·ΔV, K = ρc²/V0, ΔV = ∫u_b dS - ∫u_r dS로 선형이고, 도약 격자에서 정확히 보존된다.
use crate::collision::Law;
use crate::contact::{CONTACT_STIFFNESS, STICK_EFFECTIVE_MASS_KG, TIP_CONTACT_RADIUS_M};
use crate::math::{sqrt, PI};
use crate::membrane::{DAMPING_B0, DAMPING_B1};
use crate::radiation::{AIR_DENSITY, DRY_DISTANCE_M, SOUND_SPEED};

/// 추정 물성(보정 전). 코일형 와이어 한 줄을 등가 현으로 본 값이다.
#[derive(Debug, Clone, Copy)]
pub struct Wire {
    pub length_m: f64,
    pub density_kg_m: f64,
    pub tension_n: f64,
    pub damping_per_s: f64,
    /// 단위 길이당 접촉 강성 [N/m^2.5]
    pub stiffness_line: f64,
    pub count: usize,
}

impl Default for Wire {
    fn default() -> Self {
        Wire {
            length_m: 0.33,
            density_kg_m: 3.0e-3,
            tension_n: 5.0,
            damping_per_s: 20.0,
            stiffness_line: 2.0e8,
            count: 20,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Head {
    pub tension_n_per_m: f64,
    pub area_density_kg_m2: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Params {
    pub radius_m: f64,
    pub depth_m: f64,
    pub batter: Head,
    pub resonant: Head,
    pub wire: Wire,
    /// 와이어가 아랫막에 닿을 수 있는 상태(스트레이너 ON)인지
    pub strainer_on: bool,
    /// 공기 공동의 결합. 끄면 두 막이 독립이다(검증용).
    pub air: bool,
    pub fs: f64,
    pub seconds: f64,
    /// 타격점 r/R. y축 위(와이어와 직각 방향)에 있다.
    pub strike_rho: f64,
    pub speed_m_s: f64,
    pub damping: bool,
    pub record_energy: bool,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            radius_m: 0.1778,
            depth_m: 0.1397,
            batter: Head {
                tension_n_per_m: 3000.0,
                area_density_kg_m2: 0.353,
            },
            resonant: Head {
                tension_n_per_m: 3000.0,
                area_density_kg_m2: 0.106,
            },
            wire: Wire::default(),
            strainer_on: true,
            air: true,
            fs: 48_000.0,
            seconds: 0.5,
            strike_rho: 0.3,
            speed_m_s: 5.0,
            damping: true,
            record_energy: false,
        }
    }
}

/// 공기 강성 K = ρc²/V0 [Pa/m^3]
pub fn air_stiffness(p: &Params) -> f64 {
    AIR_DENSITY * SOUND_SPEED * SOUND_SPEED / (PI * p.radius_m * p.radius_m * p.depth_m)
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    /// 축상 1 m의 Dry 음압(윗막 + 아랫막)
    pub pressure: Vec<f64>,
    /// 윗막, 아랫막 각각의 축상 기여(진단용)
    pub batter_pressure: Vec<f64>,
    pub resonant_pressure: Vec<f64>,
    /// 윗막의 부피 변위 ∫u dS (진동수 진단용)
    pub batter_volume: Vec<f64>,
    pub resonant_volume: Vec<f64>,
    pub energy_drift: f64,
    pub max_step_increase: f64,
    pub diverged: bool,
    pub wire_contacts: usize,
    pub peak_wire_force: f64,
    pub batter_nodes: usize,
    pub resonant_nodes: usize,
    pub contact_points: usize,
}

struct Ring {
    /// 시작 지연 이후 4탭의 계수(음압 기여)
    delay: usize,
    taps: [f64; 4],
}

struct Membrane {
    n: usize,
    half: usize,
    h: f64,
    spans: Vec<(usize, usize)>,
    u: Vec<f64>,
    up: Vec<f64>,
    un: Vec<f64>,
    cell: f64,
    a: f64,
    b0k: f64,
    lam: f64,
    dam: f64,
    /// 노드당 힘 1 N이 다음 변위에 주는 양
    gain: f64,
    rings: Vec<Ring>,
    /// 행 우선 순회에서 각 노드가 속한 고리 번호
    ring_of: Vec<u32>,
    /// 고리별 변위 합: 이번, 한 스텝 전, 두 스텝 전
    ring_sum: [Vec<f64>; 3],
    volume: f64,
    volume_prev: f64,
}

impl Membrane {
    fn new(head: &Head, radius: f64, k: f64, damping: bool) -> Self {
        let c2 = head.tension_n_per_m / head.area_density_kg_m2;
        let (b0, b1) = if damping {
            (DAMPING_B0, DAMPING_B1)
        } else {
            (0.0, 0.0)
        };
        // 안정 조건 k²c²λ/4 + k·B1·c²λ ≤ 1, λ_max = 8/h² (감쇠 유무와 무관하게 같은 격자)
        let h_min = sqrt(c2 * k * k * (2.0 + 8.0 * DAMPING_B1 / k));
        let half = (radius / (h_min * 1.001)).floor() as usize;
        let h = radius / half as f64;
        let n = 2 * half + 1;
        let inside = |i: usize, j: usize| {
            let (a, b) = (i as f64 - half as f64, j as f64 - half as f64);
            a * a + b * b < (half * half) as f64
        };
        let spans = (0..n)
            .map(|j| {
                let a = (0..n).find(|i| inside(*i, j)).unwrap_or(0);
                let b = (0..n).rev().find(|i| inside(*i, j)).map_or(0, |i| i + 1);
                (a, b)
            })
            .collect();
        let cell = head.area_density_kg_m2 * h * h;
        let a = 1.0 / (1.0 + b0 * k);
        Membrane {
            n,
            half,
            h,
            spans,
            u: vec![0.0; n * n],
            up: vec![0.0; n * n],
            un: vec![0.0; n * n],
            cell,
            a,
            b0k: b0 * k,
            lam: c2 * k * k / (h * h),
            dam: 2.0 * b1 * c2 * k / (h * h),
            gain: a * k * k / cell,
            rings: Vec::new(),
            ring_of: Vec::new(),
            ring_sum: [Vec::new(), Vec::new(), Vec::new()],
            volume: 0.0,
            volume_prev: 0.0,
        }
    }

    fn nodes(&self) -> usize {
        self.spans.iter().map(|(a, b)| b - a).sum()
    }

    /// 축상 거리 z에서 각 노드까지의 지연을 3차 라그랑주 4탭으로 나눈 고리.
    /// 같은 거리(i²+j²)의 노드는 한 고리로 묶는다.
    fn build_rings(&mut self, z: f64, sign: f64, k: f64) {
        let mut classes: Vec<usize> = Vec::new();
        let mut index = vec![usize::MAX; 2 * self.half * self.half + 1];
        for (j, (s, e)) in self.spans.iter().enumerate() {
            for i in *s..*e {
                let (a, b) = (i.abs_diff(self.half), j.abs_diff(self.half));
                let r2 = a * a + b * b;
                if index[r2] == usize::MAX {
                    index[r2] = classes.len();
                    classes.push(r2);
                }
                self.ring_of.push(index[r2] as u32);
            }
        }
        // 부호: 바깥으로 움직이면 양의 음압. 가속도는 스텝 중앙 값이 아니라 해당 시각의 값이다.
        let gain = sign * AIR_DENSITY / (2.0 * PI) * self.h * self.h;
        self.rings = classes
            .into_iter()
            .map(|r2| {
                let rho = sqrt(r2 as f64) * self.h;
                let s = sqrt(z * z + rho * rho);
                let d = s / SOUND_SPEED / k;
                let base = d.ceil();
                let mu = base - d;
                let lag = [
                    -mu * (mu - 1.0) * (mu - 2.0) / 6.0,
                    (mu + 1.0) * (mu - 1.0) * (mu - 2.0) / 2.0,
                    -(mu + 1.0) * mu * (mu - 2.0) / 2.0,
                    (mu + 1.0) * mu * (mu - 1.0) / 6.0,
                ];
                // lag[i]는 지연 base + 1 - i
                let mut taps = [0.0; 4];
                for (i, l) in lag.iter().enumerate() {
                    taps[3 - i] = gain / s * l;
                }
                Ring {
                    delay: base as usize - 2,
                    taps,
                }
            })
            .collect();
        let count = self.rings.len();
        self.ring_sum = [vec![0.0; count], vec![0.0; count], vec![0.0; count]];
    }

    fn predict(&mut self) {
        let n = self.n;
        let (a, b0k, lam, dam) = (self.a, self.b0k, self.lam, self.dam);
        for j in 1..n - 1 {
            let (s, e) = self.spans[j];
            if e <= s {
                continue;
            }
            let len = e - s;
            let r = j * n + s;
            let u = &self.u;
            let up = &self.up;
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
            let o = &mut self.un[r..r + len];
            for i in 0..len {
                let lu = ul[i] + ur[i] + ud[i] + uu[i] - 4.0 * uc[i];
                let lp = pl[i] + pr[i] + pd[i] + pu[i] - 4.0 * pc[i];
                o[i] = a * (2.0 * uc[i] - (1.0 - b0k) * pc[i] + lam * lu + dam * (lu - lp));
            }
        }
    }

    /// 모든 노드에 같은 압력(노드당 힘 f_node)을 더한다.
    fn push_uniform(&mut self, f_node: f64) {
        let d = self.gain * f_node;
        for j in 0..self.n {
            let (s, e) = self.spans[j];
            for v in &mut self.un[j * self.n + s..j * self.n + e] {
                *v += d;
            }
        }
    }

    fn node_sum(&self, z: &[f64]) -> f64 {
        let mut lanes = [0.0f64; 8];
        for (j, (s, e)) in self.spans.iter().enumerate() {
            let (chunks, rest) = z[j * self.n + s..j * self.n + e].as_chunks::<8>();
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
        sum * self.h * self.h
    }

    fn kinetic_and_potential(&self, c2: f64, b1: f64, k: f64) -> f64 {
        let (mut kin, mut pot, mut cor) = (0.0, 0.0, 0.0);
        let n = self.n;
        for j in 1..n - 1 {
            let (s, e) = self.spans[j];
            for p in j * n + s..j * n + e {
                let v = (self.un[p] - self.u[p]) / k;
                kin += 0.5 * v * v;
                let lap = |z: &[f64]| 4.0 * z[p] - z[p - 1] - z[p + 1] - z[p - n] - z[p + n];
                let (ln, lo) = (lap(&self.un), lap(&self.u));
                pot += 0.5 * c2 / (self.h * self.h) * self.u[p] * ln;
                cor -= 0.5 * k * b1 * c2 / (self.h * self.h) * v * (ln - lo) / k;
            }
        }
        self.cell * (kin + pot + cor)
    }

    fn advance(&mut self) {
        std::mem::swap(&mut self.up, &mut self.u);
        std::mem::swap(&mut self.u, &mut self.un);
        self.volume_prev = self.volume;
        self.volume = self.node_sum(&self.u);
    }

    /// 이 스텝의 가속도를 고리별로 더해 음압 버퍼의 미래 위치에 나눠 싣는다.
    /// 고리 합의 2차 차분이 가속도 합과 같으므로 노드는 한 번만 읽는다.
    fn radiate(&mut self, step: usize, k: f64, out: &mut [f64]) {
        self.ring_sum.rotate_right(1);
        let [now, before, oldest] = &mut self.ring_sum;
        now.fill(0.0);
        let mut at = 0;
        for (j, (s, e)) in self.spans.iter().enumerate() {
            for v in &self.u[j * self.n + s..j * self.n + e] {
                now[self.ring_of[at] as usize] += v;
                at += 1;
            }
        }
        let inv = 1.0 / (k * k);
        for (r, ring) in self.rings.iter().enumerate() {
            let acc = (now[r] - 2.0 * before[r] + oldest[r]) * inv;
            for (t, w) in ring.taps.iter().enumerate() {
                if let Some(o) = out.get_mut(step + ring.delay + t) {
                    *o += acc * w;
                }
            }
        }
    }
}

pub fn simulate(p: &Params) -> Result<Output, String> {
    let k = 1.0 / p.fs;
    let steps = (p.seconds * p.fs).round() as usize;
    let mut batter = Membrane::new(&p.batter, p.radius_m, k, p.damping);
    let mut resonant = Membrane::new(&p.resonant, p.radius_m, k, p.damping);
    batter.build_rings(DRY_DISTANCE_M, -1.0, k);
    resonant.build_rings(DRY_DISTANCE_M + p.depth_m, 1.0, k);
    let b1 = if p.damping { DAMPING_B1 } else { 0.0 };
    let c2b = p.batter.tension_n_per_m / p.batter.area_density_kg_m2;
    let c2r = p.resonant.tension_n_per_m / p.resonant.area_density_kg_m2;

    // 와이어: 아랫막 격자의 한 행에 한 줄
    let w = &p.wire;
    let (h, n, half) = (resonant.h, resonant.n, resonant.half);
    let strands = if p.strainer_on { w.count } else { 0 };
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
    let wlam = w.tension_n / w.density_kg_m * k * k / (h * h);
    if wlam > 1.0 {
        return Err(format!("와이어 CFL 위반: λ² = {wlam}"));
    }
    let wcell = w.density_kg_m * h;
    let gw = k * k / wcell / (1.0 + wb);
    let law_w = Law(w.stiffness_line * h);
    let law_s = Law(CONTACT_STIFFNESS);
    let (mut wp, mut ww, mut wx) = (
        vec![0.0; stride * strands],
        vec![0.0; stride * strands],
        vec![0.0; stride * strands],
    );

    // 스틱: 윗막의 타격점 원판
    let bn = batter.n;
    let tip = TIP_CONTACT_RADIUS_M / batter.h;
    let cy = batter.half as f64 * (1.0 + p.strike_rho);
    let mut disc: Vec<(usize, f64)> = Vec::new();
    for j in 0..bn {
        for i in 0..bn {
            let (dx, dy) = (i as f64 - batter.half as f64, j as f64 - cy);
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
                let (s, e) = batter.spans[j];
                if i < s || i >= e {
                    return Err("스틱 원판이 막 밖입니다".into());
                }
                disc.push((j * bn + i, f64::from(hit)));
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
    let under = |z: &[f64]| {
        let mut s = 0.0;
        for (q, v) in &disc {
            s += v * z[*q];
        }
        s
    };
    let mass = STICK_EFFECTIVE_MASS_KG;
    let gs = k * k / mass;
    let (mut xp, mut x) = (-k * p.speed_m_s, 0.0);
    let air = if p.air { air_stiffness(p) } else { 0.0 };
    let scale = 0.5 * mass * p.speed_m_s * p.speed_m_s;

    let mut out = Output {
        pressure: vec![0.0; steps],
        batter_pressure: vec![0.0; steps],
        resonant_pressure: vec![0.0; steps],
        batter_nodes: batter.nodes(),
        resonant_nodes: resonant.nodes(),
        contact_points: wn * strands,
        ..Default::default()
    };
    let mut drift = 0.0f64;
    let mut increase = 0.0f64;
    let mut previous = scale;

    for step in 0..steps {
        batter.predict();
        resonant.predict();
        // 공기: 현재 부피 변화로 압력을 정한다(도약 격자의 2차 퍼텐셜).
        let dv = batter.volume - resonant.volume;
        let pressure = air * dv;
        if air != 0.0 {
            batter.push_uniform(-pressure * batter.h * batter.h);
            resonant.push_uniform(pressure * resonant.h * resonant.h);
        }
        for t in 0..strands {
            let r = t * stride;
            for i in r + 1..=r + wn {
                let lw = ww[i - 1] + ww[i + 1] - 2.0 * ww[i];
                wx[i] = (2.0 * ww[i] - (1.0 - wb) * wp[i] + wlam * lw) / (1.0 + wb);
            }
        }
        // 스틱(윗막)
        let x_free = 2.0 * x - xp;
        let eta = xp - under(&batter.up);
        let s_free = x_free - under(&batter.un) - eta;
        let fs = law_s.solve(eta, s_free, batter.gain * disc_sq + gs);
        for (q, v) in &disc {
            batter.un[*q] += batter.gain * v * fs;
        }
        let xn = x_free - gs * fs;
        // 와이어(아랫막): 노드마다 독립인 스칼라 식
        for t in 0..strands {
            let r = t * stride;
            let row = row_of(t) * n;
            for c in 1..=wn {
                let i = r + c;
                let node = row + col_of(c - 1);
                let e = resonant.up[node] - wp[i];
                let s = resonant.un[node] - wx[i] - e;
                let f = law_w.solve(e, s, resonant.gain + gw);
                if f != 0.0 {
                    resonant.un[node] -= resonant.gain * f;
                    wx[i] += gw * f;
                    out.wire_contacts += 1;
                    out.peak_wire_force = out.peak_wire_force.max(f);
                }
            }
        }

        if p.record_energy {
            let mut e = batter.kinetic_and_potential(c2b, b1, k)
                + resonant.kinetic_and_potential(c2r, b1, k);
            // 공기 퍼텐셜 ½K·ΔV_{n+1}·ΔV_n (도약 격자)
            let dv_new = batter.node_sum(&batter.un) - resonant.node_sum(&resonant.un);
            e += 0.5 * air * dv * dv_new;
            for t in 0..strands {
                for c in 1..=wn {
                    let i = t * stride + c;
                    let v = (wx[i] - ww[i]) / k;
                    let lap = 2.0 * wx[i] - wx[i - 1] - wx[i + 1];
                    e += wcell * 0.5 * v * v + 0.5 * w.tension_n / h * ww[i] * lap;
                    let node = row_of(t) * n + col_of(c - 1);
                    e += 0.5
                        * (law_w.potential(resonant.un[node] - wx[i])
                            + law_w.potential(resonant.u[node] - ww[i]));
                }
            }
            let v = (xn - x) / k;
            e += 0.5 * mass * v * v
                + 0.5
                    * (law_s.potential(xn - under(&batter.un))
                        + law_s.potential(x - under(&batter.u)));
            if !e.is_finite() {
                out.diverged = true;
            }
            drift = drift.max(((e - scale) / scale).abs());
            increase = increase.max((e - previous) / scale);
            previous = e;
        }

        batter.advance();
        resonant.advance();
        std::mem::swap(&mut wp, &mut ww);
        std::mem::swap(&mut ww, &mut wx);
        xp = x;
        x = xn;

        batter.radiate(step, k, &mut out.batter_pressure);
        resonant.radiate(step, k, &mut out.resonant_pressure);
        out.batter_volume.push(batter.volume);
        out.resonant_volume.push(resonant.volume);
        if !batter.volume.is_finite() || batter.volume.abs() > 1e3 {
            out.diverged = true;
        }
        if out.diverged {
            break;
        }
    }
    for i in 0..steps {
        out.pressure[i] = out.batter_pressure[i] + out.resonant_pressure[i];
    }
    out.energy_drift = drift;
    out.max_step_increase = increase;
    Ok(out)
}
