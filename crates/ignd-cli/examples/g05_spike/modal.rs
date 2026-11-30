#![allow(clippy::needless_range_loop)] // 여러 배열을 같은 색인으로 훑는 수치 루프

//! 후보 ①(지연된 외력)과 ②(물리 공간 충돌). 막과 와이어 모두 모달이고 접촉점에서 만난다.
//!
//! 접촉점 i의 간격 η_i = u(x_i) - w(x_i). 한 스텝 동안 힘이 일정하면 모드 적분이 정확하므로
//! η_new = η_free - G·F (G는 막과 와이어의 1스텝 유연도 합)가 되고, ②는 이 연립식을
//! 이산 기울기 힘과 함께 가우스–자이델로 푼다. ①은 직전 스텝의 η로 힘을 정한다.
use crate::common::*;
use ignd_core::contact::{tip_shape, STICK_EFFECTIVE_MASS_KG};
use ignd_core::math::{jn, sin, sqrt, PI};
use ignd_core::membrane::{modes, Stepper};

#[derive(Clone, Copy, PartialEq)]
pub enum Coupling {
    Delayed,
    Implicit,
}

struct Bank {
    steppers: Vec<Stepper>,
    mass: Vec<f64>,
    omega: Vec<f64>,
    /// [모드][접촉점] 모양값 (모드 우선 배치라 안쪽 루프가 벡터화된다)
    shape: Vec<f64>,
    points: usize,
    q: Vec<f64>,
    v: Vec<f64>,
}

impl Bank {
    fn free(&mut self, out: &mut [f64]) {
        out.fill(0.0);
        for k in 0..self.q.len() {
            let (q, v) = self.steppers[k].step(self.q[k], self.v[k], 0.0);
            self.q[k] = q;
            self.v[k] = v;
            let row = &self.shape[k * self.points..(k + 1) * self.points];
            for (o, s) in out.iter_mut().zip(row) {
                *o += s * q;
            }
        }
    }
    /// 힘이 있는 점만 모드로 투영한다.
    fn push(&mut self, f: &[f64], sign: f64, active: &[usize]) {
        for k in 0..self.q.len() {
            let row = &self.shape[k * self.points..(k + 1) * self.points];
            let mut p = 0.0;
            for &i in active {
                p += row[i] * f[i];
            }
            let a = sign * p / self.mass[k];
            self.q[k] += self.steppers[k].b1 * a;
            self.v[k] += self.steppers[k].b2 * a;
        }
    }
    fn compliance(&self, g: &mut [f64]) {
        let n = self.points;
        for k in 0..self.q.len() {
            let c = self.steppers[k].b1 / self.mass[k];
            let row = &self.shape[k * n..(k + 1) * n];
            for i in 0..n {
                for j in 0..n {
                    g[i * n + j] += c * row[i] * row[j];
                }
            }
        }
    }
    fn energy(&self) -> f64 {
        let mut e = 0.0;
        for k in 0..self.q.len() {
            let w = self.omega[k] * self.q[k];
            e += 0.5 * self.mass[k] * (self.v[k] * self.v[k] + w * w);
        }
        e
    }
}

pub struct Setup {
    pub cutoff_hz: f64,
    pub wire_points: usize,
    pub coupling: Coupling,
}

/// 접촉점 0은 스틱, 1..는 와이어.
pub fn run(case: &Case, setup: &Setup) -> Result<Outcome, String> {
    if case.wires != 1 {
        return Err("모달 후보는 와이어 1줄만 지원합니다".into());
    }
    let ins = instrument();
    let dt = 1.0 / case.fs;
    let wires = if case.wire { setup.wire_points } else { 0 };
    let n = wires + 1;
    let spacing = WIRE_LENGTH / (setup.wire_points + 1) as f64;
    let xs: Vec<f64> = (1..=wires)
        .map(|i| i as f64 * spacing - 0.5 * WIRE_LENGTH)
        .collect();
    let scale = if case.damping { 1.0 } else { 0.0 };

    let ms = modes(&ins, setup.cutoff_hz);
    let mut mem = Bank {
        steppers: Vec::new(),
        mass: Vec::new(),
        omega: Vec::new(),
        shape: Vec::new(),
        points: n,
        q: vec![0.0; ms.len()],
        v: vec![0.0; ms.len()],
    };
    // Dry 근사에 쓰는 ∫φdS (m = 0만 0이 아니다)
    let mut volume = Vec::new();
    for m in &ms {
        mem.steppers
            .push(Stepper::new(m.omega, m.gamma * scale, dt)?);
        mem.mass.push(m.mass);
        mem.omega.push(m.omega);
        mem.shape.push(tip_shape(m, ins.radius_m, STRIKE_RHO));
        for x in &xs {
            let theta = if *x >= 0.0 { 0.5 * PI } else { -0.5 * PI };
            mem.shape.push(m.shape(x.abs() / ins.radius_m, theta));
        }
        if m.m == 0 {
            volume.push(2.0 * PI * ins.radius_m * ins.radius_m * jn(1, m.zero) / m.zero);
        }
    }

    let mut wire = Bank {
        steppers: Vec::new(),
        mass: Vec::new(),
        omega: Vec::new(),
        shape: Vec::new(),
        points: n,
        q: vec![0.0; wires],
        v: vec![0.0; wires],
    };
    for p in 1..=wires {
        let omega = p as f64 * PI / WIRE_LENGTH * sqrt(WIRE_TENSION / WIRE_DENSITY);
        wire.steppers
            .push(Stepper::new(omega, WIRE_DAMPING * scale, dt)?);
        wire.mass.push(0.5 * WIRE_DENSITY * WIRE_LENGTH);
        wire.omega.push(omega);
        wire.shape.push(0.0);
        for x in &xs {
            wire.shape
                .push(sin(p as f64 * PI * (x / WIRE_LENGTH + 0.5)));
        }
    }

    let mass = STICK_EFFECTIVE_MASS_KG;
    let mut g = vec![0.0; n * n];
    mem.compliance(&mut g);
    // 스틱 힘은 막을 +로, 와이어 힘은 막을 -로 민다. 부호를 간격 기준으로 맞춘다.
    for i in 1..n {
        g[i] = -g[i];
        g[i * n] = -g[i * n];
    }
    let mut gw = vec![0.0; n * n];
    wire.compliance(&mut gw);
    for (a, b) in g.iter_mut().zip(&gw) {
        *a += b;
    }
    g[0] += 0.5 * dt * dt / mass;

    let laws: Vec<Law> = (0..n)
        .map(|i| {
            if i == 0 {
                Law::stick()
            } else {
                Law::wire(case, spacing)
            }
        })
        .collect();
    let (mut x, mut vx) = (0.0, case.speed);
    let mut eta = vec![0.0; n];
    let mut f = vec![0.0; n];
    let (mut u, mut w, mut s_free) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    let mut applied = vec![0.0; n];
    let mut out = Outcome {
        nodes: ms.len(),
        contact_points: wires,
        ..Default::default()
    };
    let mut meter = EnergyMeter::new(case.speed, 0.0);
    let mut v_prev: Vec<f64> = vec![0.0; volume.len()];

    for _ in 0..case.steps() {
        mem.free(&mut u);
        wire.free(&mut w);
        s_free[0] = x + dt * vx - u[0] - eta[0];
        for i in 1..n {
            s_free[i] = u[i] - w[i] - eta[i];
        }
        if setup.coupling == Coupling::Delayed {
            for i in 1..n {
                f[i] = laws[i].force(eta[i]);
            }
            let mut cross = 0.0;
            for j in 1..n {
                cross += g[j] * f[j];
            }
            f[0] = laws[0].solve(eta[0], s_free[0] - cross, g[0]);
        } else {
            let mut converged = false;
            for _ in 0..500 {
                let (mut change, mut top) = (0.0f64, 0.0f64);
                for i in 0..n {
                    let row = &g[i * n..(i + 1) * n];
                    let mut cross = 0.0;
                    for (a, b) in row.iter().zip(&f) {
                        cross += a * b;
                    }
                    cross -= row[i] * f[i];
                    let next = laws[i].solve(eta[i], s_free[i] - cross, row[i]);
                    change = change.max((next - f[i]).abs());
                    top = top.max(next);
                    f[i] = next;
                }
                if change <= 1e-13 * top {
                    converged = true;
                    break;
                }
            }
            if !converged {
                out.unconverged_steps += 1;
            }
        }
        let active: Vec<usize> = (0..n).filter(|i| f[*i] != 0.0).collect();
        if !active.is_empty() {
            // 막이 받는 힘: 스틱 +, 와이어 -
            for &i in &active {
                applied[i] = if i == 0 { f[0] } else { -f[i] };
            }
            mem.push(&applied, 1.0, &active);
            wire.push(&f, 1.0, &active);
        }
        for i in 0..n {
            let row = &g[i * n..(i + 1) * n];
            let mut c = 0.0;
            for (a, b) in row.iter().zip(&f) {
                c += a * b;
            }
            eta[i] += s_free[i] - c;
        }
        x += dt * vx - 0.5 * dt * dt * f[0] / mass;
        vx -= dt * f[0] / mass;

        let mut acc = 0.0;
        for k in 0..volume.len() {
            acc += volume[k] * (mem.v[k] - v_prev[k]) / dt;
            v_prev[k] = mem.v[k];
        }
        out.pressure.push(acc * radiation_gain());
        for v in &f[1..] {
            if *v > 0.0 {
                out.wire_contacts += 1;
            }
            out.peak_wire_force = out.peak_wire_force.max(*v);
        }
        if case.record_energy {
            let mut e = mem.energy() + wire.energy() + 0.5 * mass * vx * vx;
            for i in 0..n {
                e += laws[i].potential(eta[i]);
            }
            meter.add(e);
        }
        if !acc.is_finite() || acc.abs() > 1e12 {
            out.diverged = true;
            break;
        }
    }
    out.energy_drift = meter.drift;
    out.max_step_increase = meter.increase;
    Ok(out)
}
