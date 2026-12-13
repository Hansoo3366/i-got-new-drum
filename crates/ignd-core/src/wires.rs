//! 스네어 와이어(아랫막에 닿는 등가 현)의 기하·상태·갱신·접촉·에너지. 한 타 솔버(`snare`)와
//! 연주 엔진(`performance`)이 같은 코드를 쓴다.
//!
//! 기본 격자: 줄 t는 아랫막 격자의 한 행(row_of(t))에 놓이고, 와이어 노드 c(1..=wn)는 막 노드 하나와 닿는다.
//! 와이어 변위는 예압 자리에서 잰다(끝 = 0, 접촉 간격 e = u − w + 간격). 간격 = 예압 − 처짐.
//!
//! 물리 간격(`Params::wire_pitch_m`, 실험용): 줄 t를 y_t = (t − (N−1)/2)·간격에 놓고, 와이어 격자 h_w를
//! 기준 표본율 `WIRE_GRID_FS`의 CFL(c_w,max·k_ref)과 와이어 길이로 한 번 정한다(막 격자·표본율과 무관).
//! 와이어 노드는 아랫막과 쌍선형 보간 J로 닿고 힘은 Jᵀ로 돌려준다(일이 같아 에너지 보존형).
//! 같은 막 노드를 나누는 접촉점은 비선형 가우스–자이델(교차 유연도)로 함께 푼다.
use crate::collision::Law;
use crate::snare::{gap_at, Membrane, Params};

/// 물리 간격 모드의 와이어 격자를 정하는 기준 표본율 [Hz]. draft(48 kHz)에서 λ = 1, 그보다 높은 표본율에서는 λ < 1.
pub(crate) const WIRE_GRID_FS: f64 = 48_000.0;
/// 가우스–자이델의 최대 반복 수와 수렴 기준(힘의 바뀜 ≤ 기준 × 가장 큰 힘)
const MAX_SWEEPS: usize = 500;
const SWEEP_TOL: f64 = 1e-13;

/// 물리 간격 모드에서 접촉점마다 막 노드 네 개와 쌍선형 가중치
struct Coupling {
    taps: Vec<[(usize, f64); 4]>,
    /// Σ w² (자기 유연도의 막 몫)
    self_w2: Vec<f64>,
    force: Vec<f64>,
    /// 접촉점의 물리 좌표 (x, y) [m], 막 중심이 원점
    points: Vec<(f64, f64)>,
}

pub(crate) struct WireSet {
    pub(crate) strands: usize,
    /// 줄마다 와이어 노드 수(끝 제외)
    pub(crate) wn: usize,
    /// 줄마다 배열 길이 wn + 2(양 끝 포함)
    pub(crate) stride: usize,
    n: usize,
    half: usize,
    /// 가운데에서 끝까지의 노드 수
    pub(crate) reach: usize,
    /// 줄별 예압 [m]
    pub(crate) preload: Vec<f64>,
    /// 노드별 간격 [m] (끝은 0)
    pub(crate) gap: Vec<f64>,
    /// 줄별 λ² = c²k²/h²
    pub(crate) wlam: Vec<f64>,
    pub(crate) wp: Vec<f64>,
    pub(crate) ww: Vec<f64>,
    pub(crate) wx: Vec<f64>,
    /// 노드 질량 ρh [kg]
    pub(crate) wcell: f64,
    /// 감쇠 σk
    pub(crate) wb: f64,
    /// 힘 1 N이 다음 변위에 주는 양
    pub(crate) gw: f64,
    pub(crate) law: Law,
    coupling: Option<Coupling>,
}

/// 줄별 값에 쓰는 고정 수열(난수가 아님)
fn sequence(t: usize, ratio: f64) -> f64 {
    let x = (t as f64 + 1.0) * ratio;
    2.0 * (x - x.floor()) - 1.0
}

/// 에너지의 와이어 장력 항을 쓰는 꼴
pub(crate) enum TensionForm {
    /// 끝이 0에 고정: Σ ½λ(ρh/k²)·w·(−δxx w⁺) (한 타 솔버)
    FixedEnds,
    /// 끝이 움직임(레버): Σ ½λ(ρh/k²)·δ⁺w⁺·δ⁺w (연주 엔진)
    MovingEnds,
}

impl WireSet {
    /// `strands`줄(0이면 와이어 없음). 격자에 들어가지 않거나 CFL을 넘으면 거부한다.
    pub(crate) fn new(
        p: &Params,
        resonant: &Membrane,
        strands: usize,
        k: f64,
    ) -> Result<WireSet, String> {
        let w = &p.wire;
        let (h, n, half) = (resonant.h, resonant.n, resonant.half);
        if let Some(pitch) = p.wire_pitch_m {
            return Self::pitched(p, resonant, strands, k, pitch);
        }
        let reach = (0.5 * w.length_m / h).floor() as usize;
        if strands > 0 && (reach < 2 || reach > half || strands / 2 > half / 2) {
            return Err("와이어가 막 격자에 들어가지 않습니다".into());
        }
        let wn = if strands > 0 { 2 * reach - 1 } else { 0 };
        let stride = wn + 2;
        let mut set = WireSet {
            strands,
            wn,
            stride,
            n,
            half,
            reach,
            preload: Vec::new(),
            gap: vec![0.0; stride * strands],
            wlam: Vec::new(),
            wp: vec![0.0; stride * strands],
            ww: vec![0.0; stride * strands],
            wx: vec![0.0; stride * strands],
            wcell: w.density_kg_m * h,
            wb: if p.damping { w.damping_per_s * k } else { 0.0 },
            gw: 0.0,
            law: Law(w.stiffness_line * h),
            coupling: None,
        };
        for t in 0..strands {
            let (s, e) = resonant.spans[set.row_of(t)];
            if set.col_of(0) < s || set.col_of(wn - 1) >= e {
                return Err("와이어가 막 밖으로 나갑니다".into());
            }
        }
        set.fill_strands(p, k, h)?;
        Ok(set)
    }

    /// 줄별 예압·간격·장력과 CFL 검사, 힘 이득. `hw`는 와이어 노드 간격.
    fn fill_strands(&mut self, p: &Params, k: f64, hw: f64) -> Result<(), String> {
        let (w, strands, stride, wn) = (&p.wire, self.strands, self.stride, self.wn);
        let set = self;
        set.preload = (0..strands)
            .map(|t| p.wire_preload_m + p.wire_gap_spread_m * sequence(t, 0.618_033_988_749_894_9))
            .collect();
        for (i, g) in set.gap.iter_mut().enumerate() {
            let (t, c) = (i / stride, i % stride);
            if c >= 1 && c <= wn {
                *g = gap_at(c, wn, set.preload[t], p.wire_sag_m);
            }
        }
        set.wlam = (0..strands)
            .map(|t| {
                let tension = w.tension_n
                    * (1.0 + p.wire_tension_spread * sequence(t, 0.754_877_666_246_692_8));
                tension / w.density_kg_m * k * k / (hw * hw)
            })
            .collect();
        if let Some(l) = set.wlam.iter().copied().reduce(f64::max) {
            if l > 1.0 {
                return Err(format!("와이어 CFL 위반: λ² = {l}"));
            }
        }
        set.gw = k * k / set.wcell / (1.0 + set.wb);
        Ok(())
    }

    /// 물리 간격 모드. 예압·처짐·간격 편차·끝 부착·실험 물성·기록과는 아직 함께 쓰지 않는다.
    fn pitched(
        p: &Params,
        resonant: &Membrane,
        strands: usize,
        k: f64,
        pitch: f64,
    ) -> Result<WireSet, String> {
        let w = &p.wire;
        if !(pitch.is_finite() && pitch > 0.0) {
            return Err("와이어 줄 간격은 양수여야 합니다".into());
        }
        if p.wire_preload_m != 0.0
            || p.wire_gap_spread_m != 0.0
            || p.wire_sag_m != 0.0
            || p.wire_ends_on_head
            || p.record_wires
            || p.wire_extra != crate::snare::WireExtra::default()
        {
            return Err(
                "와이어 물리 간격은 예압·간격 편차·처짐·끝 부착·와이어 기록·실험 물성과 함께 쓸 수 없습니다".into(),
            );
        }
        let c_max =
            crate::math::sqrt(w.tension_n * (1.0 + p.wire_tension_spread.abs()) / w.density_kg_m);
        let segments = (w.length_m * WIRE_GRID_FS / c_max).floor() as usize;
        if strands > 0 && segments < 2 {
            return Err("와이어가 너무 짧아 와이어 격자가 생기지 않습니다".into());
        }
        let hw = w.length_m / segments as f64;
        let wn = if strands > 0 { segments - 1 } else { 0 };
        let stride = wn + 2;
        let (h, n, half) = (resonant.h, resonant.n, resonant.half);
        let mut cpl = Coupling {
            taps: Vec::with_capacity(strands * wn),
            self_w2: Vec::with_capacity(strands * wn),
            force: vec![0.0; strands * wn],
            points: Vec::with_capacity(strands * wn),
        };
        for t in 0..strands {
            let y = (t as f64 - 0.5 * (strands as f64 - 1.0)) * pitch;
            for c in 1..=wn {
                let x = -0.5 * w.length_m + c as f64 * hw;
                let (gx, gy) = (half as f64 + x / h, half as f64 + y / h);
                let (i0, j0) = (gx.floor(), gy.floor());
                let (fx, fy) = (gx - i0, gy - j0);
                if i0 < 1.0 || j0 < 1.0 {
                    return Err("와이어가 막 밖으로 나갑니다".into());
                }
                let (i0, j0) = (i0 as usize, j0 as usize);
                let mut tap = [(0, 0.0); 4];
                for (q, (di, dj, wt)) in [
                    (0, 0, (1.0 - fx) * (1.0 - fy)),
                    (1, 0, fx * (1.0 - fy)),
                    (0, 1, (1.0 - fx) * fy),
                    (1, 1, fx * fy),
                ]
                .into_iter()
                .enumerate()
                {
                    let (i, j) = (i0 + di, j0 + dj);
                    let (s, e) = resonant.spans.get(j).copied().unwrap_or((0, 0));
                    if i < s || i >= e {
                        return Err("와이어가 막 밖으로 나갑니다".into());
                    }
                    tap[q] = (j * n + i, wt);
                }
                cpl.self_w2.push(tap.iter().map(|(_, v)| v * v).sum());
                cpl.taps.push(tap);
                cpl.points.push((x, y));
            }
        }
        let mut set = WireSet {
            strands,
            wn,
            stride,
            n,
            half,
            reach: 0,
            preload: Vec::new(),
            gap: vec![0.0; stride * strands],
            wlam: Vec::new(),
            wp: vec![0.0; stride * strands],
            ww: vec![0.0; stride * strands],
            wx: vec![0.0; stride * strands],
            wcell: w.density_kg_m * hw,
            wb: if p.damping { w.damping_per_s * k } else { 0.0 },
            gw: 0.0,
            law: Law(w.stiffness_line * hw),
            coupling: Some(cpl),
        };
        set.fill_strands(p, k, hw)?;
        Ok(set)
    }

    /// 접촉점의 물리 좌표(물리 간격 모드). 기본 격자에서는 None.
    #[cfg(test)]
    pub(crate) fn contact_points(&self) -> Option<&[(f64, f64)]> {
        self.coupling.as_ref().map(|c| c.points.as_slice())
    }

    /// 줄 t 노드 c 자리의 막 변위: 기본 격자는 노드 하나, 물리 간격은 쌍선형 보간
    fn membrane_at(&self, z: &[f64], t: usize, c: usize) -> f64 {
        match &self.coupling {
            None => z[self.node(t, c)],
            Some(cpl) => {
                let tap = &cpl.taps[t * self.wn + c - 1];
                tap[0].1 * z[tap[0].0]
                    + tap[1].1 * z[tap[1].0]
                    + tap[2].1 * z[tap[2].0]
                    + tap[3].1 * z[tap[3].0]
            }
        }
    }

    /// 줄 t가 놓인 막 격자의 행
    pub(crate) fn row_of(&self, t: usize) -> usize {
        self.half + t - self.strands / 2
    }

    /// 와이어 노드 i(0..wn)가 닿는 막 격자의 열
    pub(crate) fn col_of(&self, i: usize) -> usize {
        self.half + 1 + i - self.reach
    }

    /// 줄 t의 와이어 노드 c(1..=wn)가 닿는 막 노드
    pub(crate) fn node(&self, t: usize, c: usize) -> usize {
        self.row_of(t) * self.n + self.col_of(c - 1)
    }

    /// 줄 t의 양 끝 바깥 막 노드 (왼쪽, 오른쪽)
    pub(crate) fn end_nodes(&self, t: usize) -> (usize, usize) {
        let row = self.row_of(t) * self.n;
        (row + self.half - self.reach, row + self.half + self.reach)
    }

    /// 간격이 0이 아닌 노드가 있는가(예압·처짐)
    pub(crate) fn has_gap(&self) -> bool {
        self.gap.iter().any(|d| *d != 0.0)
    }

    /// 줄별 예압이 0이 아닌가
    pub(crate) fn pressed(&self) -> bool {
        self.preload.iter().any(|d| *d != 0.0)
    }

    /// 내부 노드의 다음 변위(끝은 그대로 둔다). 굽힘·σ1 없는 현.
    pub(crate) fn advance(&mut self) {
        let (wb, stride, wn) = (self.wb, self.stride, self.wn);
        let (wp, ww, wx) = (&self.wp, &self.ww, &mut self.wx);
        for (t, lam) in self.wlam.iter().enumerate() {
            let r = t * stride;
            for i in r + 1..=r + wn {
                let lw = ww[i - 1] + ww[i + 1] - 2.0 * ww[i];
                wx[i] = (2.0 * ww[i] - (1.0 - wb) * wp[i] + lam * lw) / (1.0 + wb);
            }
        }
    }

    /// 접촉을 노드마다 독립인 스칼라 식으로 풀고 아랫막과 와이어의 다음 변위를 고친다. 힘의 합을 돌려준다.
    /// χ ≠ 0이면 Hunt–Crossley 손실 f = max(0, F(s) + c·s), c = χK[e₀]^1.5/2k.
    /// `strand_force`가 있으면 줄별 힘의 합을 덧붙인다.
    pub(crate) fn contact(
        &mut self,
        resonant: &mut Membrane,
        chi: f64,
        k: f64,
        mut strand_force: Option<&mut Vec<f64>>,
        contacts: &mut usize,
        peak: &mut f64,
    ) -> Result<f64, String> {
        if self.coupling.is_some() {
            return self.contact_coupled(resonant, contacts, peak);
        }
        let mut wire_total = 0.0;
        let (gw, law) = (self.gw, self.law);
        for t in 0..self.strands {
            let r = t * self.stride;
            let row = self.row_of(t) * self.n;
            let mut strand_total = 0.0;
            for c in 1..=self.wn {
                let i = r + c;
                let node = row + self.col_of(c - 1);
                let gap = self.gap[i];
                let e = resonant.up[node] - self.wp[i] + gap;
                let s = resonant.un[node] - self.wx[i] + gap - e;
                let g = resonant.gain + gw;
                let f = if chi == 0.0 {
                    law.solve(e, s, g)
                } else {
                    // s = s_free - g·f 를 F만 남겨 푼다. 빨리 떨어질 때 F + c·s < 0이면 접촉력은 당기지 않고
                    // 0이다(s = s_free). f ↦ f - F - c·s가 증가 함수라 자른 해도 하나뿐이고,
                    // 손실 일 (f - F)·s ≥ 0도 그대로다.
                    let c = chi * law.force(resonant.u[node] - self.ww[i] + gap) / (2.0 * k);
                    let d = 1.0 / (1.0 + g * c);
                    let cons = law.solve(e, s * d, g * d);
                    (cons + c * (s * d - g * d * cons)).max(0.0)
                };
                strand_total += f;
                if f != 0.0 {
                    resonant.un[node] -= resonant.gain * f;
                    self.wx[i] += gw * f;
                    wire_total += f;
                    *contacts += 1;
                    *peak = peak.max(f);
                }
            }
            if let Some(v) = strand_force.as_deref_mut() {
                v.push(strand_total);
            }
        }
        Ok(wire_total)
    }

    /// 물리 간격 모드의 접촉: 접촉점 p의 막 변위는 Σ w·u, 힘은 막 노드에 −w·f로 나눈다.
    /// 같은 막 노드를 나누는 점들은 비선형 가우스–자이델로 함께 푼다(점마다 자기 유연도 g·Σw² + g_w의
    /// 스칼라 식, 다른 점의 힘은 지금 값으로). 수렴하지 않으면 오류다.
    fn contact_coupled(
        &mut self,
        resonant: &mut Membrane,
        contacts: &mut usize,
        peak: &mut f64,
    ) -> Result<f64, String> {
        let Some(cpl) = self.coupling.as_mut() else {
            return Ok(0.0);
        };
        let (gw, law, gr, wn, stride) = (self.gw, self.law, resonant.gain, self.wn, self.stride);
        cpl.force.fill(0.0);
        let at = |z: &[f64], tap: &[(usize, f64); 4]| {
            tap[0].1 * z[tap[0].0]
                + tap[1].1 * z[tap[1].0]
                + tap[2].1 * z[tap[2].0]
                + tap[3].1 * z[tap[3].0]
        };
        let mut converged = false;
        for _ in 0..MAX_SWEEPS {
            let (mut change, mut scale) = (0.0f64, 0.0f64);
            for (q, tap) in cpl.taps.iter().enumerate() {
                let i = (q / wn) * stride + q % wn + 1;
                let old = cpl.force[q];
                let g_self = gr * cpl.self_w2[q];
                let e = at(&resonant.up, tap) - self.wp[i] + self.gap[i];
                // 자기 힘을 뺀 자유 상태의 상대 변위
                let free = (at(&resonant.un, tap) + g_self * old) - (self.wx[i] - gw * old);
                let s = free + self.gap[i] - e;
                let f = law.solve(e, s, g_self + gw);
                let d = f - old;
                if d != 0.0 {
                    for (a, wt) in tap {
                        resonant.un[*a] -= gr * wt * d;
                    }
                    self.wx[i] += gw * d;
                    cpl.force[q] = f;
                }
                change = change.max(d.abs());
                scale = scale.max(f.abs());
            }
            if change <= SWEEP_TOL * scale {
                converged = true;
                break;
            }
        }
        if !converged {
            return Err("와이어 접촉(물리 간격)의 가우스–자이델이 수렴하지 않았습니다".into());
        }
        let mut total = 0.0;
        for f in &cpl.force {
            total += f;
            if *f != 0.0 {
                *contacts += 1;
                *peak = peak.max(*f);
            }
        }
        Ok(total)
    }

    /// 예압·처짐이 있을 때 강한 감쇠로 정지할 때까지 이완한 정적 평형을 찾는다(본 계산과 같은 접촉식, 공기
    /// 압력 0). 끝은 고정이다. 수렴하면 와이어와 아랫막을 그 자리에 세우고(속도 0, `un`은 `u`와 같음)
    /// 정적 부피 변화 −ΔV를 돌려준다. 호출한 쪽이 정적 에너지를 센 뒤 `resonant.un`을 비운다.
    pub(crate) fn settle(
        &mut self,
        resonant: &mut Membrane,
        fs: f64,
        k: f64,
    ) -> Result<f64, String> {
        let n = resonant.n;
        let (bm, bw) = (1500.0, 400.0);
        let (am, aw) = (1.0 / (1.0 + bm * k), 1.0 / (1.0 + bw * k));
        let lam_r = resonant.lam;
        let (gmr, gwr) = (am * k * k / resonant.cell, aw * k * k / self.wcell);
        let mut settled = false;
        for _ in 0..(3.0 * fs) as usize {
            let mut speed_max = 0.0f64;
            for j in 1..n - 1 {
                let (s, e) = resonant.spans[j];
                for q in j * n + s..j * n + e {
                    let lu = resonant.u[q - 1]
                        + resonant.u[q + 1]
                        + resonant.u[q - n]
                        + resonant.u[q + n]
                        - 4.0 * resonant.u[q];
                    resonant.un[q] =
                        am * (2.0 * resonant.u[q] - (1.0 - bm * k) * resonant.up[q] + lam_r * lu);
                }
            }
            for (t, lam) in self.wlam.iter().enumerate() {
                let r = t * self.stride;
                let (wp, ww, wx) = (&self.wp, &self.ww, &mut self.wx);
                for c in 1..=self.wn {
                    let i = r + c;
                    let lw = ww[i - 1] + ww[i + 1] - 2.0 * ww[i];
                    wx[i] = aw * (2.0 * ww[i] - (1.0 - bw * k) * wp[i] + *lam * lw);
                }
                wx[r] = ww[r];
                wx[r + self.wn + 1] = ww[r + self.wn + 1];
                for c in 1..=self.wn {
                    let i = r + c;
                    let node = self.node(t, c);
                    let e = resonant.up[node] - self.wp[i] + self.gap[i];
                    let s = resonant.un[node] - self.wx[i] + self.gap[i] - e;
                    let f = self.law.solve(e, s, gmr + gwr);
                    resonant.un[node] -= gmr * f;
                    self.wx[i] += gwr * f;
                    speed_max = speed_max.max((self.wx[i] - self.ww[i]).abs() / k);
                }
            }
            for q in 0..resonant.un.len() {
                speed_max = speed_max.max((resonant.un[q] - resonant.u[q]).abs() / k);
            }
            std::mem::swap(&mut resonant.up, &mut resonant.u);
            std::mem::swap(&mut resonant.u, &mut resonant.un);
            self.rotate();
            if speed_max < 1e-9 {
                settled = true;
                break;
            }
        }
        if !settled {
            return Err("예압의 정적 평형이 3 s 안에 수렴하지 않았습니다".into());
        }
        resonant.up.copy_from_slice(&resonant.u);
        resonant.un.fill(0.0);
        self.wp.copy_from_slice(&self.ww);
        self.wx.copy_from_slice(&self.ww);
        resonant.volume = resonant.node_sum(&resonant.u);
        resonant.volume_prev = resonant.volume;
        resonant.prime_rings();
        resonant.un.copy_from_slice(&resonant.u);
        Ok(-resonant.volume)
    }

    /// 와이어(굽힘·σ1 없는 현)의 운동·장력 에너지와 접촉 퍼텐셜을 `e`에 더한다(합의 순서를 바꾸지 않는다).
    pub(crate) fn add_energy(&self, e: &mut f64, resonant: &Membrane, k: f64, form: TensionForm) {
        let (ww, wx, wcell) = (&self.ww, &self.wx, self.wcell);
        for (t, lam) in self.wlam.iter().enumerate() {
            let r = t * self.stride;
            if let TensionForm::MovingEnds = form {
                for i in r..=r + self.wn {
                    *e += 0.5 * lam * wcell / (k * k) * (wx[i + 1] - wx[i]) * (ww[i + 1] - ww[i]);
                }
            }
            for c in 1..=self.wn {
                let i = r + c;
                let v = (wx[i] - ww[i]) / k;
                match form {
                    TensionForm::FixedEnds => {
                        let lap = 2.0 * wx[i] - wx[i - 1] - wx[i + 1];
                        *e += wcell * 0.5 * v * v + 0.5 * *lam * wcell / (k * k) * ww[i] * lap;
                    }
                    TensionForm::MovingEnds => *e += self.wcell * 0.5 * v * v,
                }
                self.add_contact_energy(e, resonant, t, c);
            }
        }
    }

    /// 줄 t 노드 c의 접촉 퍼텐셜(두 스텝의 평균)
    pub(crate) fn add_contact_energy(&self, e: &mut f64, resonant: &Membrane, t: usize, c: usize) {
        let i = t * self.stride + c;
        *e += 0.5
            * (self
                .law
                .potential(self.membrane_at(&resonant.un, t, c) - self.wx[i] + self.gap[i])
                + self
                    .law
                    .potential(self.membrane_at(&resonant.u, t, c) - self.ww[i] + self.gap[i]));
    }

    /// 스텝 끝: wp ← ww ← wx
    pub(crate) fn rotate(&mut self) {
        std::mem::swap(&mut self.wp, &mut self.ww);
        std::mem::swap(&mut self.ww, &mut self.wx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snare::Head;

    fn pitched_at(fs: f64, pitch: Option<f64>) -> WireSet {
        let p = Params {
            fs,
            wire_pitch_m: pitch,
            ..Params::default()
        };
        let k = 1.0 / fs;
        let m = Membrane::new(&p.resonant, p.radius_m, k, true, 1.0).unwrap();
        WireSet::new(&p, &m, p.wire.count, k).unwrap()
    }

    /// Stage 3B (나): 물리 간격이면 draft(48 kHz)와 production(96 kHz)에서 와이어의 폭과 접촉점 좌표가 같다.
    /// 기본 격자에서는 줄 간격이 막 격자 h라 표본율에 따라 폭이 바뀐다.
    #[test]
    fn pitched_wires_do_not_depend_on_the_sample_rate() {
        let (draft, production) = (
            pitched_at(48_000.0, Some(0.0035)),
            pitched_at(96_000.0, Some(0.0035)),
        );
        let (a, b) = (
            draft.contact_points().unwrap(),
            production.contact_points().unwrap(),
        );
        assert_eq!(a.len(), b.len());
        assert!(a
            .iter()
            .zip(b)
            .all(|(p, q)| p.0.to_bits() == q.0.to_bits() && p.1.to_bits() == q.1.to_bits()));
        let width = |pts: &[(f64, f64)]| {
            let ys = pts.iter().map(|p| p.1);
            ys.clone().fold(f64::NEG_INFINITY, f64::max) - ys.fold(f64::INFINITY, f64::min)
        };
        assert!((width(a) - 19.0 * 0.0035).abs() < 1e-15);
        assert_eq!(width(a).to_bits(), width(b).to_bits());
        assert_eq!(
            (draft.wn, draft.wcell.to_bits()),
            (production.wn, production.wcell.to_bits())
        );
        // 쌍선형 가중치의 합은 1
        for cpl in [&draft, &production].map(|w| w.coupling.as_ref().unwrap()) {
            assert!(cpl
                .taps
                .iter()
                .all(|t| (t.iter().map(|x| x.1).sum::<f64>() - 1.0).abs() < 1e-12));
        }
        // 기본 격자: 줄 간격 = 막 격자 h(표본율에 따라 다름)
        let (d0, p0) = (pitched_at(48_000.0, None), pitched_at(96_000.0, None));
        assert!(d0.contact_points().is_none() && d0.wn != p0.wn);
        let head = Head {
            ..Params::default().resonant
        };
        let h = |fs: f64| Membrane::new(&head, 0.1778, 1.0 / fs, true, 1.0).unwrap().h;
        // 막 격자는 반지름에 정수 칸이 들어가게 잡혀 비가 정확히 2는 아니다(약 2).
        let ratio = h(48_000.0) / h(96_000.0);
        assert!(ratio > 1.8 && ratio < 2.2, "{ratio}");
    }

    #[test]
    fn pitched_wires_reject_unsupported_options() {
        let k = 1.0 / 48_000.0;
        let base = Params {
            wire_pitch_m: Some(0.0035),
            ..Params::default()
        };
        let m = Membrane::new(&base.resonant, base.radius_m, k, true, 1.0).unwrap();
        for bad in [
            Params {
                wire_preload_m: 1e-4,
                ..base
            },
            Params {
                wire_sag_m: 1e-5,
                ..base
            },
            Params {
                wire_gap_spread_m: 1e-5,
                ..base
            },
            Params {
                wire_ends_on_head: true,
                ..base
            },
            Params {
                record_wires: true,
                ..base
            },
            Params {
                wire_pitch_m: Some(0.0),
                ..base
            },
            Params {
                wire_pitch_m: Some(0.05),
                ..base
            },
            Params {
                fs: 40_000.0,
                ..base
            },
        ] {
            let kk = 1.0 / bad.fs;
            let mm = Membrane::new(&bad.resonant, bad.radius_m, kk, true, 1.0).unwrap();
            assert!(
                WireSet::new(&bad, &mm, bad.wire.count, kk).is_err(),
                "{:?}",
                bad.wire_pitch_m
            );
        }
        assert!(WireSet::new(&base, &m, base.wire.count, k).is_ok());
    }
}
