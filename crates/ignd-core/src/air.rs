//! 두 막과 결합하는 3차원 공기(실험용, experiments/log.md "공기(3차원)").
//!
//! 압력 p는 정수 스텝, 속도 v는 반 스텝에 있는 도약 격자다. 막의 u^{n+1}은 p^n만 쓰고, 공기는 막의 (u^{n+1} - u^n)/k를 쓴다.
//! 막은 두께 0의 벽이다. 막 면의 v는 항상 0으로 두고 벽의 부피 흐름을 인접한 공기 칸에 직접 넣는다.
use crate::math::sqrt;
#[cfg(test)]
use crate::math::PI;
use crate::radiation::{AIR_DENSITY, SOUND_SPEED};

/// 3차원 공기의 설정. 둘 다 거짓이면 공기 없이 막 격자만 맞춘 대조군이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AirVolume {
    pub inside: bool,
    pub outside: bool,
    /// 드럼에서 바깥 경계까지의 여유 [m]
    pub margin_m: f64,
    /// 바깥 경계를 구면파 임피던스로 흡수한다(끄면 강체 벽, 에너지 검증용).
    pub absorbing: bool,
    /// 공동 깊이를 나누는 층 수. 칸이 클수록 싸다. None이면 안정 한계까지 잘게 나눈다.
    pub layers: Option<usize>,
    /// 막 근처의 바깥 층만 얇게 한다(`OUTER_LAYERS_M`). 성긴 칸의 반 칸 질량 오차를 줄인다.
    pub graded: bool,
    /// 성긴 칸에서 빠지는 반 칸의 공기 질량 ρh/2를 막의 면밀도에 더한다(`layers`와 함께).
    pub wall_mass: bool,
}

/// 막의 바깥쪽 면에 더할 공기 질량 [kg/m²]
pub(crate) fn wall_mass(cfg: &AirVolume, depth: f64, k: f64) -> Result<f64, String> {
    if !cfg.wall_mass || !cfg.outside {
        return Ok(0.0);
    }
    Ok(0.5 * AIR_DENSITY * outer_layers(cfg, cell_size(cfg, depth, k)?)[0])
}

/// `graded`일 때 막에서 멀어지는 순서의 바깥 층 두께 [m]. 그 뒤는 칸 크기 h다.
pub(crate) const OUTER_LAYERS_M: [f64; 3] = [0.009, 0.014, 0.020];

/// 바깥 층의 두께(막에 가까운 순). 여유를 채울 때까지 쌓는다.
fn outer_layers(cfg: &AirVolume, h: f64) -> Vec<f64> {
    if !cfg.outside {
        return vec![h];
    }
    let mut out = Vec::new();
    let mut sum = 0.0;
    while sum < cfg.margin_m || out.len() < 2 {
        let d = if cfg.graded {
            OUTER_LAYERS_M.get(out.len()).copied().unwrap_or(h).min(h)
        } else {
            h
        };
        out.push(d);
        sum += d;
    }
    out
}

/// 막에 붙는 안쪽·바깥쪽 공기 칸의 두께 (안, 바깥) [m]
pub(crate) fn touching_cells(cfg: &AirVolume, depth: f64, k: f64) -> Result<(f64, f64), String> {
    let h = cell_size(cfg, depth, k)?;
    Ok((h, outer_layers(cfg, h)[0]))
}

/// 공기 칸의 크기 [m]. 시간 간격의 안정 한계보다 작은 층 수는 거부한다.
pub(crate) fn cell_size(cfg: &AirVolume, depth: f64, k: f64) -> Result<f64, String> {
    let h_min = SOUND_SPEED * k * sqrt(3.0) * 1.0001;
    let finest = (depth / h_min).floor() as usize;
    let layers = cfg.layers.unwrap_or(finest);
    let h = depth / layers as f64;
    if layers < 2 || layers > finest {
        return Err(format!(
            "공기 층 수가 2..={finest}을 벗어났습니다: {layers}"
        ));
    }
    let thin = if cfg.graded && cfg.outside {
        OUTER_LAYERS_M[0].min(h)
    } else {
        h
    };
    let rate = SOUND_SPEED * SOUND_SPEED * k * k * (2.0 / (h * h) + 1.0 / (thin * thin));
    if rate > 1.0 {
        return Err(format!(
            "얇은 공기 층이 시간 간격의 안정 한계보다 작습니다: {rate}"
        ));
    }
    Ok(h)
}

/// 3차원 공기 격자의 치수. `Air::new`와 명세 검사(예산·마이크)가 같은 계산을 쓴다.
pub(crate) struct Grid {
    pub(crate) h: f64,
    pub(crate) nd: usize,
    /// 바깥 층의 두께(막에 가까운 순). 개수가 윗막 면의 z다.
    pub(crate) outer: Vec<f64>,
    pub(crate) half: usize,
    pub(crate) nx: usize,
    pub(crate) ny: usize,
    pub(crate) nz: usize,
}

/// 메모리를 잡지 않고 격자 치수를 정한다. 막 면이 한 칸도 없으면(반지름이 칸보다 작으면) 거부한다.
pub(crate) fn grid(cfg: &AirVolume, radius: f64, depth: f64, k: f64) -> Result<Grid, String> {
    let h = cell_size(cfg, depth, k)?;
    let nd = (depth / h).round() as usize;
    let outer = outer_layers(cfg, h);
    let side = if cfg.outside {
        ((cfg.margin_m / h).ceil() as usize).max(2)
    } else {
        1
    };
    let half = (radius / h).ceil() as usize + side;
    // 중심에 가장 가까운 칸 중심 (h/2, h/2)이 원 밖이면 막 면이 없다(`Air::new`의 판정과 같은 식).
    let c = 0.5 * h;
    let reaches = c * c + c * c < radius * radius;
    if !reaches {
        return Err(format!(
            "드럼 반지름({radius} m)이 공기 칸({h} m)보다 작아 막과 닿는 공기 면이 없습니다"
        ));
    }
    let pad = outer.len();
    Ok(Grid {
        h,
        nd,
        outer,
        half,
        nx: 2 * half,
        ny: 2 * half,
        nz: nd + 2 * pad,
    })
}

impl Grid {
    /// 공기 칸 수(넘침 없이 f64로 센다)
    pub(crate) fn cells(&self) -> f64 {
        self.nx as f64 * self.ny as f64 * self.nz as f64
    }

    pub(crate) fn mic(
        &self,
        cfg: &AirVolume,
        at: [f64; 3],
        depth: f64,
    ) -> Result<MicWeights, String> {
        mic_weights(
            cfg,
            (self.nx, self.ny, self.nz),
            self.h,
            self.outer.len(),
            at,
            depth,
        )
    }
}

/// 마이크 한 점의 칸 8개와 가중치
pub(crate) type MicWeights = [(usize, f64); 8];

/// 바깥 공기의 점 (x, y, 윗막 위 높이 z)의 압력을 칸 8개의 가중합으로 나타낸다(삼선형).
/// 윗막 위나 아랫막 아래로 한 칸 이상 떨어진, 격자 안의 점만 받는다. `top`은 윗막 면의 z다.
fn mic_weights(
    cfg: &AirVolume,
    (nx, ny, nz): (usize, usize, usize),
    h: f64,
    top: usize,
    at: [f64; 3],
    depth: f64,
) -> Result<MicWeights, String> {
    let plane = nx * ny;
    let above = at[2] >= h;
    let below = -at[2] - depth >= h;
    let g = [
        at[0] / h + nx as f64 / 2.0 - 0.5,
        at[1] / h + ny as f64 / 2.0 - 0.5,
        top as f64 - at[2] / h - 0.5,
    ];
    let inside = |q: f64, n: usize| q >= 0.0 && q + 1.0 < n as f64;
    if !cfg.outside
        || cfg.graded
        || !(above || below)
        || !(inside(g[0], nx) && inside(g[1], ny) && inside(g[2], nz))
    {
        return Err("마이크는 균등 격자의 바깥 공기 안, 막에서 한 칸 이상 떨어져야 합니다".into());
    }
    let mut out = [(0, 0.0); 8];
    for (q, o) in out.iter_mut().enumerate() {
        let mut cell = 0;
        let mut weight = 1.0;
        for (axis, stride) in [(0, 1), (1, nx), (2, plane)] {
            let (i, f) = (g[axis].floor(), g[axis] - g[axis].floor());
            let next = q >> axis & 1;
            cell += (i as usize + next) * stride;
            weight *= if next == 1 { f } else { 1.0 - f };
        }
        *o = (cell, weight);
    }
    Ok(out)
}

/// 점성 손실 σ [m]의 안정 조건(균등 격자에서만). σ = 0이면 검사하지 않는다.
pub(crate) fn check_viscosity(cfg: &AirVolume, h: f64, k: f64, sigma: f64) -> Result<(), String> {
    if sigma == 0.0 {
        return Ok(());
    }
    let ck = SOUND_SPEED * k;
    if !(sigma > 0.0 && 3.0 * ck * ck + 6.0 * ck * sigma <= h * h) || cfg.graded {
        return Err("공기 점성이 격자의 안정 조건을 벗어났습니다".into());
    }
    Ok(())
}

/// 안정 조건을 위해 막 격자에 두는 여유(`tension_headroom`과 같은 뜻). 막에 붙는 공기 한 층의 강성을 감당한다.
pub(crate) const HEAD_HEADROOM: f64 = 1.02;

#[derive(Clone, Copy)]
struct Link {
    node: usize,
    /// 면 번호(막 안의 공기 면 목록의 첨자)
    face: [usize; 4],
    weight: [f64; 4],
}

/// 막 한 장과 공기 면의 결합
struct Head {
    links: Vec<Link>,
    /// `graded`: 같은 면에 속한 이웃 노드의 구간 (시작 노드, 길이, 면)
    runs: Vec<(usize, usize, usize)>,
    /// 면마다 위·아래 공기 칸
    cells: Vec<(usize, usize)>,
    node_area: f64,
    flow: Vec<f64>,
}

#[derive(Clone, Copy)]
struct Edge {
    cell: usize,
    /// Σ cosθ/(ρc)와 Σ cosθ/(ρr)
    conductance: f64,
    inertance: f64,
    state: f64,
    before: f64,
    /// 1/(1 + ½κg) 미리 계산(`graded`)
    inverse: f64,
}

pub(crate) struct Air {
    nx: usize,
    ny: usize,
    nz: usize,
    /// 윗막 면의 z
    top: usize,
    /// 가로 칸 크기와 층별 두께
    h: f64,
    dz: Vec<f64>,
    k: f64,
    /// 막 면: 윗막은 z = top, 아랫막은 z = bottom 의 면
    p: Vec<f64>,
    vx: Vec<f64>,
    vy: Vec<f64>,
    vz: Vec<f64>,
    blocked_x: Vec<Vec<usize>>,
    blocked_y: Vec<Vec<usize>>,
    blocked_z: Vec<Vec<usize>>,
    edges: Vec<Edge>,
    batter: Head,
    resonant: Head,
    cfg: AirVolume,
    /// 직전 압력(에너지 계산용, 기록할 때만)
    previous: Vec<f64>,
    keep_previous: bool,
    /// 점성 손실 β = cσk [m²]. 0이면 계산하지 않는다.
    beta: f64,
    loss: Vec<f64>,
    /// 칸마다 열린 면(비트 1: x, 2: y, 4: z). 바깥 경계와 막힌 면은 0이다.
    open: Vec<u8>,
}

/// 막 격자(노드 위치 x, y와 노드 번호)를 공기 면에 쌍선형으로 잇는다.
fn links(
    nodes: &[(usize, f64, f64)],
    face_of: &[usize],
    (nx, ny): (usize, usize),
    h: f64,
) -> Vec<Link> {
    let locate = |x: f64, n: usize| {
        let g = x / h + n as f64 / 2.0 - 0.5;
        let i = g.floor();
        (i as usize, g - i)
    };
    nodes
        .iter()
        .map(|(node, x, y)| {
            let ((i, fx), (j, fy)) = (locate(*x, nx), locate(*y, ny));
            let mut face = [0usize; 4];
            let mut weight = [0.0; 4];
            let mut total = 0.0;
            for (q, (di, dj, w)) in [
                (0, 0, (1.0 - fx) * (1.0 - fy)),
                (1, 0, fx * (1.0 - fy)),
                (0, 1, (1.0 - fx) * fy),
                (1, 1, fx * fy),
            ]
            .into_iter()
            .enumerate()
            {
                let f = face_of[(j + dj) * nx + i + di];
                if f != usize::MAX {
                    face[q] = f;
                    weight[q] = w;
                    total += w;
                }
            }
            if total <= 1e-9 {
                // 이웃 면이 모두 막 밖이면 가장 가까운 면 하나에 붙인다.
                let mut best = (f64::MAX, 0);
                for (c, f) in face_of.iter().enumerate() {
                    if *f == usize::MAX {
                        continue;
                    }
                    let a = ((c % nx) as f64 - nx as f64 / 2.0 + 0.5) * h - x;
                    let b = ((c / nx) as f64 - ny as f64 / 2.0 + 0.5) * h - y;
                    if a * a + b * b < best.0 {
                        best = (a * a + b * b, *f);
                    }
                }
                face[0] = best.1;
                weight = [1.0, 0.0, 0.0, 0.0];
                total = 1.0;
            }
            for w in &mut weight {
                *w /= total;
            }
            Link {
                node: *node,
                face,
                weight,
            }
        })
        .collect()
}

/// 노드마다 들어 있는(없으면 가장 가까운) 공기 면을 찾아 연속 구간으로 묶는다.
fn runs(
    nodes: &[(usize, f64, f64)],
    face_of: &[usize],
    (nx, ny): (usize, usize),
    h: f64,
) -> Vec<(usize, usize, usize)> {
    let mut out: Vec<(usize, usize, usize)> = Vec::new();
    for (node, x, y) in nodes {
        let i = (x / h + nx as f64 / 2.0).floor() as usize;
        let j = (y / h + ny as f64 / 2.0).floor() as usize;
        let mut face = face_of[j * nx + i];
        if face == usize::MAX {
            let mut best = f64::MAX;
            for (c, f) in face_of.iter().enumerate() {
                if *f == usize::MAX {
                    continue;
                }
                let a = ((c % nx) as f64 - nx as f64 / 2.0 + 0.5) * h - x;
                let b = ((c / nx) as f64 - ny as f64 / 2.0 + 0.5) * h - y;
                if a * a + b * b < best {
                    best = a * a + b * b;
                    face = *f;
                }
            }
        }
        match out.last_mut() {
            Some((start, len, f)) if *f == face && *start + *len == *node => *len += 1,
            _ => out.push((*node, 1, face)),
        }
    }
    out
}

/// 고정된 8줄 합(결정적)
fn difference_sum(a: &[f64], b: &[f64]) -> f64 {
    let mut lanes = [0.0f64; 8];
    let (ca, ra) = a.as_chunks::<8>();
    let (cb, rb) = b.as_chunks::<8>();
    for (x, y) in ca.iter().zip(cb) {
        for i in 0..8 {
            lanes[i] += x[i] - y[i];
        }
    }
    for (x, y) in ra.iter().zip(rb) {
        lanes[0] += x - y;
    }
    let mut sum = 0.0;
    for l in lanes {
        sum += l;
    }
    sum
}

impl Head {
    /// 노드별 (위 압력 - 아래 압력)을 바깥/안 중 켜진 쪽만 골라 힘으로 바꾼다.
    fn force(&self, p: &[f64], above: bool, below: bool, gain: f64, un: &mut [f64]) {
        for (start, len, face) in &self.runs {
            let (a, b) = self.cells[*face];
            let mut sum = 0.0;
            if above {
                sum += p[a];
            }
            if below {
                sum -= p[b];
            }
            let d = gain * self.node_area * sum;
            for v in &mut un[*start..*start + *len] {
                *v += d;
            }
        }
        for l in &self.links {
            let mut sum = 0.0;
            for (f, w) in l.face.iter().zip(&l.weight) {
                if *w != 0.0 {
                    let (a, b) = self.cells[*f];
                    if above {
                        sum += w * p[a];
                    }
                    if below {
                        sum -= w * p[b];
                    }
                }
            }
            un[l.node] += gain * self.node_area * sum;
        }
    }

    /// 벽의 아래 방향 부피 흐름(면마다)
    fn gather(&mut self, u: &[f64], un: &[f64], k: f64) {
        self.flow.fill(0.0);
        for (start, len, face) in &self.runs {
            let r = *start..*start + *len;
            self.flow[*face] += difference_sum(&un[r.clone()], &u[r]) / k * self.node_area;
        }
        for l in &self.links {
            let q = (un[l.node] - u[l.node]) / k * self.node_area;
            for (f, w) in l.face.iter().zip(&l.weight) {
                self.flow[*f] += w * q;
            }
        }
    }
}

pub(crate) struct Geometry<'a> {
    pub radius: f64,
    pub depth: f64,
    /// (노드 번호, x, y)와 노드 면적
    pub batter: (&'a [(usize, f64, f64)], f64),
    pub resonant: (&'a [(usize, f64, f64)], f64),
}

impl Air {
    pub(crate) fn new(
        cfg: AirVolume,
        g: &Geometry,
        k: f64,
        keep_previous: bool,
    ) -> Result<Air, String> {
        let Grid {
            h,
            nd,
            outer,
            half,
            nx,
            ny,
            nz,
        } = grid(&cfg, g.radius, g.depth, k)?;
        let pad = outer.len();
        let (top, bottom) = (pad, pad + nd);
        let size = nx * ny * nz;
        let dz: Vec<f64> = outer
            .iter()
            .rev()
            .copied()
            .chain((0..nd).map(|_| h))
            .chain(outer.iter().copied())
            .collect();
        let total: f64 = dz.iter().fold(0.0, |a, d| a + d);
        let mut level = Vec::with_capacity(nz);
        let mut at_z = -0.5 * total;
        for d in &dz {
            level.push(at_z + 0.5 * d);
            at_z += d;
        }
        let mut face_of = vec![usize::MAX; nx * ny];
        let mut faces: Vec<usize> = Vec::new();
        for j in 0..ny {
            for i in 0..nx {
                let x = (i as f64 - half as f64 + 0.5) * h;
                let y = (j as f64 - half as f64 + 0.5) * h;
                if x * x + y * y < g.radius * g.radius {
                    face_of[j * nx + i] = faces.len();
                    faces.push(j * nx + i);
                }
            }
        }
        if faces.is_empty() {
            return Err("막과 닿는 공기 면이 없습니다".into());
        }
        let inside = |c: usize| face_of[c] != usize::MAX;
        let mut blocked_x = vec![Vec::new(); nz];
        let mut blocked_y = vec![Vec::new(); nz];
        let mut blocked_z = vec![Vec::new(); nz];
        for z in top..bottom {
            for j in 1..ny {
                for i in 1..nx {
                    let c = j * nx + i;
                    if inside(c) != inside(c - 1) {
                        blocked_x[z].push(z * nx * ny + c);
                    }
                    if inside(c) != inside(c - nx) {
                        blocked_y[z].push(z * nx * ny + c);
                    }
                }
            }
        }
        for z in [top, bottom] {
            for c in &faces {
                blocked_z[z].push(z * nx * ny + c);
            }
        }
        let head = |(nodes, area): (&[(usize, f64, f64)], f64), z: usize| Head {
            links: if cfg.layers.is_some() {
                Vec::new()
            } else {
                links(nodes, &face_of, (nx, ny), h)
            },
            runs: if cfg.layers.is_some() {
                runs(nodes, &face_of, (nx, ny), h)
            } else {
                Vec::new()
            },
            cells: faces
                .iter()
                .map(|c| ((z - 1) * nx * ny + c, z * nx * ny + c))
                .collect(),
            node_area: area,
            flow: vec![0.0; faces.len()],
        };
        let mut edges = Vec::new();
        if cfg.outside && cfg.absorbing {
            for z in 0..nz {
                for j in 0..ny {
                    for i in 0..nx {
                        let on = |q: usize, n: usize| q == 0 || q + 1 == n;
                        if !(on(i, nx) || on(j, ny) || on(z, nz)) {
                            continue;
                        }
                        // 칸 중심이 아니라 바깥 면에서의 방향과 거리
                        let at = |q: usize, n: usize| (q as f64 - n as f64 / 2.0 + 0.5) * h;
                        let w = if cfg.graded { level[z] } else { at(z, nz) };
                        let (x, y) = (at(i, nx), at(j, ny));
                        let (mut a, mut b) = (0.0, 0.0);
                        let mut add = |fx: f64, fy: f64, fz: f64, normal: f64, scale: f64| {
                            let r = sqrt(fx * fx + fy * fy + fz * fz);
                            let cosine = normal.abs() / r;
                            a += scale * cosine / (AIR_DENSITY * SOUND_SPEED);
                            b += scale * cosine / (AIR_DENSITY * r);
                        };
                        let shift = |q: usize, n: usize, v: f64, d: f64| {
                            if q == 0 {
                                v - 0.5 * d
                            } else if q + 1 == n {
                                v + 0.5 * d
                            } else {
                                v
                            }
                        };
                        if on(i, nx) {
                            let f = shift(i, nx, x, h);
                            add(f, y, w, f, 1.0);
                        }
                        if on(j, ny) {
                            let f = shift(j, ny, y, h);
                            add(x, f, w, f, 1.0);
                        }
                        if on(z, nz) {
                            let f = shift(z, nz, w, dz[z]);
                            add(x, y, f, f, h / dz[z]);
                        }
                        edges.push(Edge {
                            cell: (z * ny + j) * nx + i,
                            conductance: a,
                            inertance: b,
                            state: 0.0,
                            before: 0.0,
                            inverse: 1.0
                                / (1.0
                                    + 0.5
                                        * (AIR_DENSITY * SOUND_SPEED * SOUND_SPEED * k / h)
                                        * (a + 0.5 * k * b)),
                        });
                    }
                }
            }
        }
        Ok(Air {
            nx,
            ny,
            nz,
            top,
            h,
            dz,
            k,
            p: vec![0.0; size],
            vx: vec![0.0; size],
            vy: vec![0.0; size],
            vz: vec![0.0; size],
            blocked_x,
            blocked_y,
            blocked_z,
            edges,
            batter: head(g.batter, top),
            resonant: head(g.resonant, bottom),
            cfg,
            previous: if keep_previous {
                vec![0.0; size]
            } else {
                Vec::new()
            },
            keep_previous,
            beta: 0.0,
            loss: Vec::new(),
            open: Vec::new(),
        })
    }

    /// 바깥 공기의 점 (x, y, 윗막 위 높이 z)의 칸 8개와 가중치(`mic_weights`).
    pub(crate) fn mic(&self, at: [f64; 3], depth: f64) -> Result<MicWeights, String> {
        mic_weights(
            &self.cfg,
            (self.nx, self.ny, self.nz),
            self.h,
            self.top,
            at,
            depth,
        )
    }

    pub(crate) fn pressure_at(&self, mic: &[(usize, f64); 8]) -> f64 {
        let mut sum = 0.0;
        for (c, w) in mic {
            sum += w * self.p[*c];
        }
        sum
    }

    /// 점성 손실 σ [m]: ∂ttΨ = c²ΔΨ + cσΔ∂tΨ. 균등 격자에서만 쓴다.
    pub(crate) fn set_viscosity(&mut self, sigma: f64) -> Result<(), String> {
        if sigma == 0.0 {
            return Ok(());
        }
        check_viscosity(&self.cfg, self.h, self.k, sigma)?;
        let ck = SOUND_SPEED * self.k;
        self.beta = ck * sigma;
        self.loss = vec![0.0; self.p.len()];
        let (nx, ny) = (self.nx, self.ny);
        let plane = nx * ny;
        self.open = (0..self.p.len())
            .map(|c| {
                let (i, j) = (c % nx, c % plane / nx);
                u8::from(i > 0) | u8::from(j > 0) << 1 | u8::from(c >= plane) << 2
            })
            .collect();
        for (list, bit) in [
            (&self.blocked_x, 1u8),
            (&self.blocked_y, 2),
            (&self.blocked_z, 4),
        ] {
            for c in list.iter().flatten() {
                self.open[*c] &= !bit;
            }
        }
        Ok(())
    }

    /// loss = βΔp^n. 열린 면으로만 흐른다.
    fn viscous_loss(&mut self) {
        let a = self.beta / (self.h * self.h);
        let steps = [(1u8, 1), (2, self.nx), (4, self.nx * self.ny)];
        self.loss.fill(0.0);
        for (c, open) in self.open.iter().enumerate() {
            for (bit, step) in steps {
                if open & bit != 0 {
                    let q = a * (self.p[c] - self.p[c - step]);
                    self.loss[c] -= q;
                    self.loss[c - step] += q;
                }
            }
        }
    }

    /// p^n이 두 막에 주는 힘을 un에 더한다(gain = 노드당 힘 1 N의 변위).
    pub(crate) fn push(
        &self,
        (bn, batter_gain): (&mut [f64], f64),
        (rn, resonant_gain): (&mut [f64], f64),
    ) {
        let c = self.cfg;
        self.batter
            .force(&self.p, c.outside, c.inside, batter_gain, bn);
        self.resonant
            .force(&self.p, c.inside, c.outside, resonant_gain, rn);
    }

    /// v^{n+1/2}와 p^{n+1}. 막은 (u, u^{n+1}) 쌍으로 준다.
    pub(crate) fn advance(&mut self, batter: (&[f64], &[f64]), resonant: (&[f64], &[f64])) {
        self.batter.gather(batter.0, batter.1, self.k);
        self.resonant.gather(resonant.0, resonant.1, self.k);
        if self.keep_previous {
            self.previous.copy_from_slice(&self.p);
        }
        for e in &mut self.edges {
            e.before = self.p[e.cell];
        }
        if self.beta != 0.0 {
            self.viscous_loss();
        }
        let nz = self.nz;
        let cv = self.k / (AIR_DENSITY * self.h);
        let kappa = AIR_DENSITY * SOUND_SPEED * SOUND_SPEED * self.k / self.h;
        for z in 0..nz {
            let cz = if z > 0 {
                self.k / (AIR_DENSITY * (0.5 * (self.dz[z - 1] + self.dz[z])))
            } else {
                0.0
            };
            self.velocity_slab(z, cv, cz);
            if z > 0 {
                self.pressure_slab(z - 1, kappa);
            }
        }
        self.pressure_slab(nz - 1, kappa);
        for (p, l) in self.p.iter_mut().zip(&self.loss) {
            *p += l;
        }
        // 막이 밀어낸 부피. 아래(+)로 움직이면 아래 칸은 눌리고 위 칸은 늘어난다.
        let c = self.cfg;
        let plane = self.nx * self.ny;
        let per_volume = AIR_DENSITY * SOUND_SPEED * SOUND_SPEED * self.k;
        let area = self.h * self.h;
        for (head, (above, below)) in [
            (&self.batter, (c.outside, c.inside)),
            (&self.resonant, (c.inside, c.outside)),
        ] {
            for ((a, b), q) in head.cells.iter().zip(&head.flow) {
                if above {
                    self.p[*a] -= per_volume / self.dz[a / plane] / area * q;
                }
                if below {
                    self.p[*b] += per_volume / self.dz[b / plane] / area * q;
                }
            }
        }
        // 흡수 경계: 바깥 면의 v = g·p̄ + w, w' = b·p̄ (p̄는 두 스텝의 평균). 수동이다.
        for e in &mut self.edges {
            let free = self.p[e.cell];
            let g = e.conductance + 0.5 * self.k * e.inertance;
            let drive = 0.5 * (free + e.before) - 0.5 * kappa * e.state;
            let mean = if self.cfg.graded {
                drive * e.inverse
            } else {
                drive / (1.0 + 0.5 * kappa * g)
            };
            self.p[e.cell] = 2.0 * mean - e.before;
            e.state += self.k * e.inertance * mean;
        }
    }

    fn velocity_slab(&mut self, z: usize, cv: f64, cz: f64) {
        let (nx, ny) = (self.nx, self.ny);
        let plane = nx * ny;
        let base = z * plane;
        for j in 0..ny {
            let r = base + j * nx;
            let pc = &self.p[r..r + nx];
            for ((v, a), b) in self.vx[r + 1..r + nx].iter_mut().zip(&pc[1..]).zip(pc) {
                *v -= cv * (a - b);
            }
            if j > 0 {
                let pb = &self.p[r - nx..r];
                for ((v, a), b) in self.vy[r..r + nx].iter_mut().zip(pc).zip(pb) {
                    *v -= cv * (a - b);
                }
            }
            if z > 0 {
                // 아래 slab의 p는 아직 갱신되지 않았다(이 함수 뒤에 갱신한다).
                let pb = &self.p[r - plane..r - plane + nx];
                for ((v, a), b) in self.vz[r..r + nx].iter_mut().zip(pc).zip(pb) {
                    *v -= cz * (a - b);
                }
            }
        }
        for q in &self.blocked_x[z] {
            self.vx[*q] = 0.0;
        }
        for q in &self.blocked_y[z] {
            self.vy[*q] = 0.0;
        }
        for q in &self.blocked_z[z] {
            self.vz[*q] = 0.0;
        }
    }

    fn pressure_slab(&mut self, z: usize, kappa: f64) {
        let (nx, ny, nz) = (self.nx, self.ny, self.nz);
        let plane = nx * ny;
        let kz = AIR_DENSITY * SOUND_SPEED * SOUND_SPEED * self.k / self.dz[z];
        for j in 0..ny {
            let r = z * plane + j * nx;
            let p = &mut self.p[r..r + nx];
            let x = &self.vx[r..r + nx];
            for i in 0..nx - 1 {
                p[i] -= kappa * (x[i + 1] - x[i]);
            }
            p[nx - 1] += kappa * x[nx - 1];
            let y = &self.vy[r..r + nx];
            for (p, v) in p.iter_mut().zip(y) {
                *p += kappa * v;
            }
            if j + 1 < ny {
                for (p, v) in p.iter_mut().zip(&self.vy[r + nx..r + 2 * nx]) {
                    *p -= kappa * v;
                }
            }
            for (p, v) in p.iter_mut().zip(&self.vz[r..r + nx]) {
                *p += kz * v;
            }
            if z + 1 < nz {
                for (p, v) in p.iter_mut().zip(&self.vz[r + plane..r + plane + nx]) {
                    *p -= kz * v;
                }
            }
        }
    }

    /// 공기 에너지 ½ρv² + ½p^n p^{n+1}/(ρc²) + 경계에 저장된 관성 [J]
    pub(crate) fn energy(&self) -> f64 {
        let plane = self.nx * self.ny;
        let area = self.h * self.h;
        let (mut kinetic, mut potential, mut stored) = (0.0, 0.0, 0.0);
        for z in 0..self.nz {
            let r = z * plane..(z + 1) * plane;
            let mut side = 0.0;
            for v in self.vx[r.clone()].iter().chain(&self.vy[r.clone()]) {
                side += v * v;
            }
            kinetic += side * area * self.dz[z];
            if z > 0 {
                let mut up = 0.0;
                for v in &self.vz[r.clone()] {
                    up += v * v;
                }
                kinetic += up * area * (0.5 * (self.dz[z - 1] + self.dz[z]));
            }
            let mut sum = 0.0;
            for (a, b) in self.p[r.clone()].iter().zip(&self.previous[r]) {
                sum += a * b;
            }
            potential += sum * area * self.dz[z];
        }
        for e in &self.edges {
            stored += e.state * e.state / e.inertance * self.h * self.dz[e.cell / plane];
        }
        // 점성 손실의 이산 항 ¼Cβ|∇p^n|²: 열린 면의 제곱합은 -p·Δp와 같다(loss = βΔp^n).
        let mut viscous = 0.0;
        for (p, l) in self.previous.iter().zip(&self.loss) {
            viscous -= p * l;
        }
        0.25 / (AIR_DENSITY * SOUND_SPEED * SOUND_SPEED) * viscous * area * self.h
            + 0.5 * AIR_DENSITY * kinetic
            + 0.5 / (AIR_DENSITY * SOUND_SPEED * SOUND_SPEED) * potential
            + 0.5 * stored
    }

    /// 시험용: 바깥의 윗면 평면 전체를 강체 배플로 막는다.
    #[cfg(test)]
    fn add_baffle(&mut self) {
        let plane = self.nx * self.ny;
        let z = self.top;
        for c in 0..plane {
            self.blocked_z[z].push(z * plane + c);
        }
        self.blocked_z[z].sort_unstable();
        self.blocked_z[z].dedup();
    }
}

/// 강체 원판의 등가 반지름(계단 면적) [m]
#[cfg(test)]
fn equivalent_radius(a: &Air) -> f64 {
    sqrt(a.batter.cells.len() as f64 * a.h * a.h / PI)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{cos, jn, sin};

    const RADIUS: f64 = 0.1778;
    const DEPTH: f64 = 0.1397;

    /// 면 중심에 노드를 둔 막(면마다 같은 속도)
    fn face_nodes(k: f64, layers: Option<usize>) -> (Vec<(usize, f64, f64)>, f64) {
        let cfg = AirVolume {
            inside: false,
            outside: true,
            margin_m: 0.0,
            absorbing: false,
            layers,
            graded: false,
            wall_mass: false,
        };
        let h = cell_size(&cfg, DEPTH, k).unwrap();
        let m = (RADIUS / h).ceil() as i64 + 1;
        let mut nodes = Vec::new();
        for j in -m..m {
            for i in -m..m {
                let (x, y) = ((i as f64 + 0.5) * h, (j as f64 + 0.5) * h);
                if x * x + y * y < RADIUS * RADIUS {
                    nodes.push((nodes.len(), x, y));
                }
            }
        }
        (nodes, h * h)
    }

    /// O2: 닫힌 강체 원통의 축방향 첫 공명 c/2L
    #[test]
    fn closed_cylinder_axial_resonance() {
        let k = 1.0 / 96_000.0;
        let (nodes, area) = face_nodes(k, None);
        let cfg = AirVolume {
            inside: true,
            outside: false,
            margin_m: 0.0,
            absorbing: false,
            layers: None,
            graded: false,
            wall_mass: false,
        };
        let g = Geometry {
            radius: RADIUS,
            depth: DEPTH,
            batter: (&nodes, area),
            resonant: (&nodes, area),
        };
        let mut air = Air::new(cfg, &g, k, false).unwrap();
        let plane = air.nx * air.ny;
        let layers = air.resonant.cells[0].1 / plane - air.batter.cells[0].1 / plane;
        let heads = air.batter.cells.clone();
        for (_, below) in &heads {
            for z in 0..layers {
                air.p[below + z * plane] = cos(PI * (z as f64 + 0.5) / layers as f64);
            }
        }
        let zero = vec![0.0; nodes.len()];
        let at = heads[0].1;
        let mut crossings = Vec::new();
        let mut last = air.p[at];
        for step in 0..2000 {
            air.advance((&zero, &zero), (&zero, &zero));
            let now = air.p[at];
            if last > 0.0 && now <= 0.0 {
                crossings.push(step as f64 + last / (last - now));
            }
            last = now;
        }
        let n = crossings.len();
        let hz = (n - 1) as f64 / ((crossings[n - 1] - crossings[0]) * k);
        let expected = SOUND_SPEED / (2.0 * DEPTH);
        assert!((hz / expected - 1.0).abs() < 0.02, "{hz} {expected}");
    }

    /// 닫힌 원통의 축방향 모드 m이 점성으로 진폭 exp(−½cσk²t)만큼 준다. σ = 0이면 줄지 않는다.
    #[test]
    fn viscosity_damps_axial_modes_at_the_plane_wave_rate() {
        let k = 1.0 / 96_000.0;
        let (nodes, area) = face_nodes(k, None);
        let cfg = AirVolume {
            inside: true,
            outside: false,
            margin_m: 0.0,
            absorbing: false,
            layers: None,
            graded: false,
            wall_mass: false,
        };
        let g = Geometry {
            radius: RADIUS,
            depth: DEPTH,
            batter: (&nodes, area),
            resonant: (&nodes, area),
        };
        for (mode, sigma) in [(4.0, 5.0e-5), (8.0, 5.0e-5), (8.0, 2.0e-5), (8.0, 0.0)] {
            let mut air = Air::new(cfg, &g, k, true).unwrap();
            air.set_viscosity(sigma).unwrap();
            let plane = air.nx * air.ny;
            let layers = air.resonant.cells[0].1 / plane - air.batter.cells[0].1 / plane;
            for (_, below) in &air.batter.cells.clone() {
                for z in 0..layers {
                    air.p[below + z * plane] = cos(mode * PI * (z as f64 + 0.5) / layers as f64);
                }
            }
            let zero = vec![0.0; nodes.len()];
            let mut energy = Vec::new();
            for step in 0..=500 {
                air.advance((&zero, &zero), (&zero, &zero));
                if step == 0 || step == 500 {
                    energy.push(air.energy());
                }
            }
            let wave = 2.0 / air.h * sin(0.5 * mode * PI / layers as f64);
            let want = SOUND_SPEED * sigma * wave * wave * 500.0 * k;
            let got = -crate::math::log10(energy[1] / energy[0]) * std::f64::consts::LN_10;
            assert!(
                (got - want).abs() < 0.05 * want + 1e-9,
                "{mode} {sigma}: {got} {want}"
            );
        }
    }

    /// 점성의 이산 항까지 넣은 에너지는 매 스텝 늘지 않는다(점성이 안정 한계 근처일 때도).
    #[test]
    fn viscous_energy_never_grows_at_any_step() {
        let k = 1.0 / 96_000.0;
        let (nodes, area) = face_nodes(k, None);
        let cfg = AirVolume {
            inside: true,
            outside: false,
            margin_m: 0.0,
            absorbing: false,
            layers: None,
            graded: false,
            wall_mass: false,
        };
        let g = Geometry {
            radius: RADIUS,
            depth: DEPTH,
            batter: (&nodes, area),
            resonant: (&nodes, area),
        };
        let mut air = Air::new(cfg, &g, k, true).unwrap();
        air.set_viscosity(5.0e-5).unwrap();
        let plane = air.nx * air.ny;
        let layers = air.resonant.cells[0].1 / plane - air.batter.cells[0].1 / plane;
        for (_, below) in &air.batter.cells.clone() {
            for z in 0..layers {
                air.p[below + z * plane] = cos(5.0 * PI * (z as f64 + 0.5) / layers as f64);
            }
        }
        let zero = vec![0.0; nodes.len()];
        air.advance((&zero, &zero), (&zero, &zero));
        let first = air.energy();
        let mut last = first;
        for _ in 0..200 {
            air.advance((&zero, &zero), (&zero, &zero));
            let now = air.energy();
            assert!(now - last < 1e-12 * first, "{now} {last}");
            last = now;
        }
        assert!(last < 0.9 * first);
    }

    /// 마이크의 보간은 선형 장에서 정확하고, 막·쉘 안·격자 밖·한 칸보다 가까운 점은 거부한다.
    #[test]
    fn mic_interpolates_a_linear_field_and_rejects_bad_points() {
        let k = 1.0 / 96_000.0;
        let (nodes, area) = face_nodes(k, None);
        let mut cfg = AirVolume {
            inside: false,
            outside: true,
            margin_m: 0.12,
            absorbing: true,
            layers: None,
            graded: false,
            wall_mass: false,
        };
        let g = Geometry {
            radius: RADIUS,
            depth: DEPTH,
            batter: (&nodes, area),
            resonant: (&nodes, area),
        };
        let mut air = Air::new(cfg, &g, k, false).unwrap();
        let (nx, ny, h) = (air.nx, air.ny, air.h);
        let top = air.batter.cells[0].1 / (nx * ny);
        for c in 0..air.p.len() {
            let x = ((c % nx) as f64 - nx as f64 / 2.0 + 0.5) * h;
            let y = ((c / nx % ny) as f64 - ny as f64 / 2.0 + 0.5) * h;
            let z = (top as f64 - (c / (nx * ny)) as f64 - 0.5) * h;
            air.p[c] = 1.0 + 2.0 * x - 3.0 * y + 5.0 * z;
        }
        for at in [
            [0.12, -0.03, 0.05],
            [0.0, 0.1, -DEPTH - 0.05],
            [-0.07, 0.011, 0.0071],
        ] {
            let m = air.mic(at, DEPTH).unwrap();
            let want = 1.0 + 2.0 * at[0] - 3.0 * at[1] + 5.0 * at[2];
            assert!((air.pressure_at(&m) - want).abs() < 1e-12, "{at:?}");
        }
        for bad in [
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.5 * h],
            [0.0, 0.0, -0.05],
            [0.0, 0.0, -DEPTH - 0.5 * h],
            [0.0, 0.0, 0.5],
            [0.0, 0.0, -DEPTH - 0.5],
            [1.0, 0.0, 0.05],
            [0.0, -1.0, 0.05],
            [f64::NAN, 0.0, 0.05],
        ] {
            assert!(air.mic(bad, DEPTH).is_err(), "{bad:?}");
        }
        cfg.outside = false;
        cfg.inside = true;
        let closed = Air::new(cfg, &g, k, false).unwrap();
        assert!(closed.mic([0.0, 0.0, 0.01], DEPTH).is_err());
    }

    /// 공기가 쉘과 막(막힌 면)을 지나 새지 않는다: 안쪽만 채운 압력은 점성이 있어도 바깥으로 나가지 않는다.
    #[test]
    fn viscosity_does_not_leak_through_walls() {
        let k = 1.0 / 96_000.0;
        let (nodes, area) = face_nodes(k, None);
        let cfg = AirVolume {
            inside: true,
            outside: true,
            margin_m: 0.03,
            absorbing: false,
            layers: None,
            graded: false,
            wall_mass: false,
        };
        let g = Geometry {
            radius: RADIUS,
            depth: DEPTH,
            batter: (&nodes, area),
            resonant: (&nodes, area),
        };
        let mut air = Air::new(cfg, &g, k, false).unwrap();
        air.set_viscosity(5.0e-5).unwrap();
        let plane = air.nx * air.ny;
        let layers = air.resonant.cells[0].1 / plane - air.batter.cells[0].1 / plane;
        let mut inner = vec![false; air.p.len()];
        for (_, below) in &air.batter.cells.clone() {
            for z in 0..layers {
                inner[below + z * plane] = true;
                air.p[below + z * plane] = 1.0 + (z as f64) * 0.1;
            }
        }
        let before: f64 = air.p.iter().sum();
        let zero = vec![0.0; nodes.len()];
        for _ in 0..50 {
            air.advance((&zero, &zero), (&zero, &zero));
        }
        for (p, i) in air.p.iter().zip(&inner) {
            assert!(*i || *p == 0.0);
        }
        // 닫힌 공간이라 압력의 합은 그대로다.
        let after: f64 = air.p.iter().sum();
        assert!((after / before - 1.0).abs() < 1e-10);
    }

    #[test]
    fn viscosity_is_limited_by_the_grid() {
        let k = 1.0 / 96_000.0;
        let (nodes, area) = face_nodes(k, None);
        let mut cfg = AirVolume {
            inside: false,
            outside: true,
            margin_m: 0.12,
            absorbing: true,
            layers: None,
            graded: false,
            wall_mass: false,
        };
        let g = Geometry {
            radius: RADIUS,
            depth: DEPTH,
            batter: (&nodes, area),
            resonant: (&nodes, area),
        };
        let mut air = Air::new(cfg, &g, k, false).unwrap();
        assert!(air.set_viscosity(2.0e-6).is_ok());
        for bad in [-1.0e-6, 1.0e-3, f64::NAN] {
            assert!(air.set_viscosity(bad).is_err());
        }
        // 여유는 6cσk 몫까지 센다: σ = (h² − 3c²k²)/(6ck) 바로 위는 거부
        let ck = SOUND_SPEED * k;
        let limit = (air.h * air.h - 3.0 * ck * ck) / (6.0 * ck);
        assert!(air.set_viscosity(0.99 * limit).is_ok());
        assert!(air.set_viscosity(1.01 * limit).is_err());
        cfg.layers = Some(4);
        cfg.graded = true;
        let mut thin = Air::new(cfg, &g, 1.0 / 96_000.0, false).unwrap();
        assert!(thin.set_viscosity(2.0e-6).is_err());
    }

    /// Struve H1(x) (급수, x ≤ 4에서 충분)
    fn struve_h1(x: f64) -> f64 {
        let mut term = 2.0 * x * x / (3.0 * PI);
        let mut sum = 0.0;
        for m in 1..40 {
            sum += term;
            let m = m as f64;
            term *= -x * x / ((2.0 * m + 1.0) * (2.0 * m + 3.0));
        }
        sum
    }

    /// O3: 강체 배플의 원판 피스톤. (저항, 공기 질량) ÷ 정확식
    fn piston(hz: f64, margin_m: f64, layers: Option<usize>, graded: bool) -> (f64, f64) {
        let k = 1.0 / 48_000.0;
        let (nodes, area) = face_nodes(k, layers);
        let cfg = AirVolume {
            inside: false,
            outside: true,
            margin_m,
            absorbing: true,
            layers,
            graded,
            wall_mass: false,
        };
        let g = Geometry {
            radius: RADIUS,
            depth: DEPTH,
            batter: (&nodes, area),
            resonant: (&nodes, area),
        };
        let mut air = Air::new(cfg, &g, k, false).unwrap();
        air.add_baffle();
        let a = equivalent_radius(&air);
        let w = 2.0 * PI * hz;
        let steps = (0.1 / k) as usize;
        let fit = (3.0 / hz / k).round() as usize;
        let zero = vec![0.0; nodes.len()];
        let (mut re, mut im) = (0.0, 0.0);
        for step in 0..steps {
            // 속도 sin(ωt) (t = (n+1/2)k)를 낼 변위 쌍
            let t = (step as f64 + 0.5) * k;
            let ramp = (t / 0.03).min(1.0);
            let v = ramp * sin(w * t);
            let un = vec![-v * k; nodes.len()];
            air.advance((&zero, &un), (&zero, &zero));
            if step >= steps - fit {
                // 벽은 위로 v. 윗막 위쪽 칸의 p^{n+1}
                let t1 = (step as f64 + 1.0) * k;
                let mut force = 0.0;
                for (above, _) in &air.batter.cells {
                    force += air.p[*above] * area;
                }
                re += force * sin(w * t1);
                im += force * cos(w * t1);
            }
        }
        // F = R·v + M·dv/dt → sin 성분 R, cos 성분 ωM
        let (re, im) = (2.0 * re / fit as f64, 2.0 * im / fit as f64);
        let x = 2.0 * w / SOUND_SPEED * a;
        let z0 = AIR_DENSITY * SOUND_SPEED * PI * a * a;
        let resistance = z0 * (1.0 - 2.0 * jn(1, x) / x);
        let reactance = z0 * 2.0 * struve_h1(x) / x;
        (re / resistance, im / reactance)
    }

    /// 얇은 층이 시간 간격의 안정 한계를 넘으면 거부한다(막의 여유 검사와 별개).
    #[test]
    fn thin_layers_must_fit_the_time_step() {
        let mut cfg = AirVolume {
            inside: false,
            outside: true,
            margin_m: 0.12,
            absorbing: true,
            layers: Some(4),
            graded: true,
            wall_mass: false,
        };
        assert!(cell_size(&cfg, DEPTH, 1.0 / 48_000.0).is_ok());
        assert!(cell_size(&cfg, DEPTH, 1.0 / 30_000.0).is_err());
        cfg.graded = false;
        assert!(cell_size(&cfg, DEPTH, 1.0 / 30_000.0).is_ok());
    }

    /// 방법 C: 균등 성긴 격자 + 막에 더한 반 칸 질량이 같은 기준을 만족한다.
    #[test]
    fn coarse_wall_mass_matches_the_piston() {
        for layers in [4, 6, 8] {
            for hz in [100.0, 200.0, 300.0] {
                let (r, m) = piston_with_wall(hz, layers);
                assert!((r - 1.0).abs() < 0.25, "{layers} {hz} Hz 저항 {r}");
                assert!((m - 1.0).abs() < 0.10, "{layers} {hz} Hz 질량 {m}");
            }
        }
    }

    /// 반 칸의 공기 질량 ρh/2. 바깥 공기가 없거나 보정을 끄면 0이다.
    #[test]
    fn wall_mass_is_half_a_cell_of_air() {
        let k = 1.0 / 48_000.0;
        let mut cfg = AirVolume {
            inside: false,
            outside: true,
            margin_m: 0.12,
            absorbing: true,
            layers: Some(4),
            graded: false,
            wall_mass: true,
        };
        let expected = 0.5 * AIR_DENSITY * DEPTH / 4.0;
        assert!((wall_mass(&cfg, DEPTH, k).unwrap() / expected - 1.0).abs() < 1e-12);
        cfg.outside = false;
        assert_eq!(wall_mass(&cfg, DEPTH, k).unwrap(), 0.0);
        cfg.outside = true;
        cfg.wall_mass = false;
        assert_eq!(wall_mass(&cfg, DEPTH, k).unwrap(), 0.0);
    }

    /// 격자 공기의 리액턴스에 ω·ρh/2·πa²를 더해 정확식과 비교한다.
    fn piston_with_wall(hz: f64, layers: usize) -> (f64, f64) {
        let (r, m) = piston(hz, 0.12, Some(layers), false);
        let h = DEPTH / layers as f64;
        let (nodes, area) = face_nodes(1.0 / 48_000.0, Some(layers));
        let s = nodes.len() as f64 * area;
        let a = sqrt(s / PI);
        let w = 2.0 * PI * hz;
        let x = 2.0 * w / SOUND_SPEED * a;
        let reactance = AIR_DENSITY * SOUND_SPEED * s * 2.0 * struve_h1(x) / x;
        (r, m + w * 0.5 * AIR_DENSITY * h * s / reactance)
    }

    /// 성긴 바깥 공기(막 근처만 얇은 층)도 같은 기준을 만족한다.
    #[test]
    fn coarse_baffled_piston_radiation_impedance() {
        for layers in [4, 8] {
            for hz in [100.0, 200.0, 300.0] {
                let (r, m) = piston(hz, 0.12, Some(layers), true);
                assert!((r - 1.0).abs() < 0.25, "{layers} {hz} Hz 저항 {r}");
                assert!((m - 1.0).abs() < 0.10, "{layers} {hz} Hz 질량 {m}");
            }
        }
    }

    #[test]
    fn baffled_piston_radiation_impedance() {
        for hz in [100.0, 200.0, 300.0] {
            let (r, m) = piston(hz, 0.12, None, false);
            assert!((r - 1.0).abs() < 0.25, "{hz} Hz 저항 {r}");
            assert!((m - 1.0).abs() < 0.10, "{hz} Hz 질량 {m}");
        }
    }

    /// 작업 1-3: 반지름이 칸 대각선의 반보다 작으면 막 면이 없다. `grid`와 `Air::new`가 패닉 대신 Err를 낸다.
    #[test]
    fn drum_smaller_than_an_air_cell_is_rejected() {
        let cfg = AirVolume {
            inside: true,
            outside: true,
            margin_m: 0.12,
            absorbing: true,
            layers: Some(8),
            graded: false,
            wall_mass: true,
        };
        let (k, depth) = (1.0 / 96_000.0, 0.1397);
        let h = depth / 8.0;
        let e = grid(&cfg, 0.7 * h, depth, k).err().unwrap();
        assert!(e.contains("공기 면이 없습니다"), "{e}");
        let ok = grid(&cfg, 0.75 * h, depth, k).unwrap();
        assert_eq!((ok.nx, ok.nz), (2 * (1 + 7), 8 + 2 * 7));
        let nodes = [(0, 0.0, 0.0)];
        let g = Geometry {
            radius: 0.7 * h,
            depth,
            batter: (&nodes, 1.0e-6),
            resonant: (&nodes, 1.0e-6),
        };
        assert!(Air::new(cfg, &g, k, false).is_err());
        // 등록한 프리셋의 격자는 `Air::new`가 실제로 만드는 것과 같다.
        let r = 0.5 * 0.3556;
        let g = Geometry { radius: r, ..g };
        let air = Air::new(cfg, &g, k, false).unwrap();
        let dims = grid(&cfg, r, depth, k).unwrap();
        assert_eq!(
            (air.nx, air.ny, air.nz, air.top),
            (dims.nx, dims.ny, dims.nz, 7)
        );
        assert_eq!(dims.cells(), air.p.len() as f64);
        assert_eq!(dims.cells(), 28_512.0);
    }
}
