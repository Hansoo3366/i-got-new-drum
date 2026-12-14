//! Spatial Engine(G4-1, 기획서 8절 SP-01~04): 직육면체 방의 Image Source Method(Allen & Berkley 1979) RIR.
//!
//! - 이미지: 축마다 정수 k의 좌표 x_k = kL + (k 짝수면 x_s, 홀수면 L − x_s). 벽 x=0과 x=L의 반사 횟수는
//!   k ≥ 0이면 (⌊k/2⌋, ⌈k/2⌉), k < 0이면 (⌈|k|/2⌉, ⌊|k|/2⌋)다. 차수 |k_x| + |k_y| + |k_z| ≤ N, 순서 고정.
//! - 진폭: Π β^횟수 · g(입사 방향) · exp(−a r) / (4π r). β = √(1 − α)(각도 무관 압력 반사 계수, 단일 대역).
//! - 분수 지연: Hann 창 sinc(반폭 L = 16 표본). RIR 앞에 `lead` 칸을 두어 비인과 꼬리를 자르지 않는다.
//! - 공기 흡수: 광대역 단일값 exp(−a r). 주파수 의존, 대역별 흡음, 산란, 후기 잔향 확산 근사는 하지 않는다.
use crate::analysis::fft;
use crate::math::{cos, exp, ln, log10, sin, sqrt, PI};
use crate::radiation::SOUND_SPEED;
use serde::{Deserialize, Serialize};

/// 분수 지연 창 sinc의 반폭 [표본]
pub const SINC_HALF: usize = 16;
/// ISO 9613-1, 20 °C·50 %RH·1 kHz의 공기 흡수 4.66 dB/km를 압력 Np/m로
pub const AIR_ABSORPTION_NP_PER_M: f64 = 4.66e-3 / 8.685_889_638_065_037;
/// 이미지 차수 상한(수치 방어선): 이미지 수는 약 (4/3)N³
pub const MAX_ORDER: usize = 100;

/// 6면 순서: 서(x=0), 동(x=Lx), 남(y=0), 북(y=Ly), 바닥(z=0), 천장(z=Lz)
pub const FACES: [&str; 6] = ["west", "east", "south", "north", "floor", "ceiling"];

/// 표면 재질. 흡음률은 단일 대역 대표값이고, 내가 정한 값이며 측정 DB가 아니다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    AnechoicWedge,
    AcousticPanel,
    AcousticTile,
    Carpet,
    Wood,
    Drywall,
    Glass,
    Stone,
    Concrete,
}

impl Material {
    pub fn alpha(self) -> f64 {
        match self {
            Material::AnechoicWedge => 1.0,
            Material::AcousticPanel => 0.70,
            Material::AcousticTile => 0.60,
            Material::Carpet => 0.30,
            Material::Wood => 0.10,
            Material::Drywall => 0.06,
            Material::Glass => 0.04,
            Material::Stone => 0.03,
            Material::Concrete => 0.02,
        }
    }
}

/// 한 면: 흡음률 숫자 또는 재질 이름
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Surface {
    Alpha(f64),
    Material(Material),
}

impl Surface {
    fn alpha(self) -> f64 {
        match self {
            Surface::Alpha(a) => a,
            Surface::Material(m) => m.alpha(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EachSurface {
    pub west: Surface,
    pub east: Surface,
    pub south: Surface,
    pub north: Surface,
    pub floor: Surface,
    pub ceiling: Surface,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupedSurface {
    pub walls: Surface,
    pub floor: Surface,
    pub ceiling: Surface,
}

/// 6면을 따로 주거나, 벽/바닥/천장으로 묶어 준다.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Surfaces {
    Each(EachSurface),
    Grouped(GroupedSurface),
}

impl Surfaces {
    pub fn alphas(&self) -> [f64; 6] {
        match self {
            Surfaces::Each(s) => {
                [s.west, s.east, s.south, s.north, s.floor, s.ceiling].map(Surface::alpha)
            }
            Surfaces::Grouped(s) => {
                let w = s.walls.alpha();
                [w, w, w, w, s.floor.alpha(), s.ceiling.alpha()]
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomPreset {
    Anechoic,
    RecordingStudio,
    PracticeRoom,
    Cathedral,
}

impl RoomPreset {
    /// 잔향이 긴 것부터(스튜디오 선택 목록 순서)
    pub const ALL: [RoomPreset; 4] = [
        RoomPreset::Cathedral,
        RoomPreset::PracticeRoom,
        RoomPreset::RecordingStudio,
        RoomPreset::Anechoic,
    ];

    pub fn name(self) -> &'static str {
        match self {
            RoomPreset::Anechoic => "anechoic",
            RoomPreset::RecordingStudio => "recording_studio",
            RoomPreset::PracticeRoom => "practice_room",
            RoomPreset::Cathedral => "cathedral",
        }
    }

    /// (치수, 면, 기본 차수). 치수와 재질은 전형적인 예로 내가 정한 값이다.
    pub fn defaults(self) -> ([f64; 3], Surfaces, usize) {
        use Material::*;
        let grouped = |walls, floor, ceiling| {
            Surfaces::Grouped(GroupedSurface {
                walls: Surface::Material(walls),
                floor: Surface::Material(floor),
                ceiling: Surface::Material(ceiling),
            })
        };
        match self {
            RoomPreset::Anechoic => (
                [6.0, 6.0, 4.0],
                grouped(AnechoicWedge, AnechoicWedge, AnechoicWedge),
                0,
            ),
            RoomPreset::RecordingStudio => (
                [8.0, 6.0, 3.5],
                grouped(AcousticPanel, Wood, AcousticTile),
                20,
            ),
            RoomPreset::PracticeRoom => ([4.0, 3.5, 2.6], grouped(Drywall, Wood, Drywall), 60),
            RoomPreset::Cathedral => ([40.0, 20.0, 25.0], grouped(Stone, Stone, Stone), 40),
        }
    }
}

/// 명세의 방(`room`). 프리셋이 있으면 그 값을 기본으로 쓰고, 준 필드가 덮어쓴다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<RoomPreset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions_m: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surfaces: Option<Surfaces>,
    /// 이미지 반사 차수 상한(프리셋 기본값, 프리셋이 없으면 10)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_order: Option<usize>,
    /// 광대역 공기 흡수 [Np/m](기본: ISO 9613-1 1 kHz 값)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub air_absorption_np_per_m: Option<f64>,
}

/// 계산에 쓰는 방
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Room {
    pub dimensions_m: [f64; 3],
    /// 6면의 에너지 흡음률(`FACES` 순서)
    pub alpha: [f64; 6],
    pub max_order: usize,
    pub air_absorption_np_per_m: f64,
}

impl RoomSpec {
    /// 프리셋과 덮어쓴 값을 합쳐 방을 만든다. `realistic`이면 치수를 실존 범위로 제한한다.
    pub fn resolve(&self, realistic: bool) -> Result<Room, String> {
        let base = self.preset.map(RoomPreset::defaults);
        let dims = self
            .dimensions_m
            .or(base.map(|b| b.0))
            .ok_or("room: 프리셋이 없으면 dimensions_m이 필요합니다")?;
        let surfaces = self
            .surfaces
            .or(base.map(|b| b.1))
            .ok_or("room: 프리셋이 없으면 surfaces가 필요합니다")?;
        let max_order = self.max_order.or(base.map(|b| b.2)).unwrap_or(10);
        let air = self
            .air_absorption_np_per_m
            .unwrap_or(AIR_ABSORPTION_NP_PER_M);
        let (lo, hi) = if realistic {
            (2.0, 100.0)
        } else {
            (0.1, 1000.0)
        };
        for (i, d) in dims.iter().enumerate() {
            if !(d.is_finite() && *d >= lo && *d <= hi) {
                return Err(format!(
                    "room.dimensions_m[{i}]={d}이(가) 허용 범위 [{lo}, {hi}] 밖입니다"
                ));
            }
        }
        let alpha = surfaces.alphas();
        for (face, a) in FACES.iter().zip(alpha) {
            if !(a.is_finite() && (0.0..=1.0).contains(&a)) {
                return Err(format!(
                    "room.surfaces.{face}의 흡음률 {a}이(가) [0, 1] 밖입니다"
                ));
            }
        }
        if max_order > MAX_ORDER {
            return Err(format!(
                "room.max_order={max_order}이(가) 상한 {MAX_ORDER}를 넘습니다"
            ));
        }
        if !(air.is_finite() && (0.0..=1.0).contains(&air)) {
            return Err(format!(
                "room.air_absorption_np_per_m={air}이(가) [0, 1] 밖입니다"
            ));
        }
        Ok(Room {
            dimensions_m: dims,
            alpha,
            max_order,
            air_absorption_np_per_m: air,
        })
    }
}

/// 이미지 음원 하나
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Image {
    pub position: [f64; 3],
    /// 반사 계수의 곱 Π β^횟수
    pub reflection: f64,
    pub order: usize,
}

/// 축 하나의 이미지 좌표와 (x=0 쪽, x=L 쪽) 반사 횟수
fn axis_image(k: i64, length: f64, source: f64) -> (f64, usize, usize) {
    let x = k as f64 * length + if k % 2 == 0 { source } else { length - source };
    let a = k.unsigned_abs() as usize;
    let (half_down, half_up) = (a / 2, a.div_ceil(2));
    if k >= 0 {
        (x, half_down, half_up)
    } else {
        (x, half_up, half_down)
    }
}

fn power(beta: f64, n: usize) -> f64 {
    let mut p = 1.0;
    for _ in 0..n {
        p *= beta;
    }
    p
}

impl Room {
    pub fn volume(&self) -> f64 {
        let [x, y, z] = self.dimensions_m;
        x * y * z
    }

    /// 6면 면적(`FACES` 순서)
    pub fn areas(&self) -> [f64; 6] {
        let [x, y, z] = self.dimensions_m;
        [y * z, y * z, x * z, x * z, x * y, x * y]
    }

    /// 압력 반사 계수 β = √(1 − α)
    pub fn beta(&self) -> [f64; 6] {
        self.alpha.map(|a| sqrt(1.0 - a))
    }

    /// 점이 방 안(경계에서 `margin` 이상)인지
    pub fn contains(&self, p: [f64; 3], margin: f64) -> bool {
        (0..3).all(|i| p[i].is_finite() && p[i] >= margin && p[i] <= self.dimensions_m[i] - margin)
    }

    /// 차수 ≤ `max_order`의 이미지(직접음 포함). k_x, k_y, k_z 오름차순.
    pub fn images(&self, source: [f64; 3]) -> Vec<Image> {
        let n = self.max_order as i64;
        let beta = self.beta();
        let mut out = Vec::new();
        for kx in -n..=n {
            let (x, wx0, wx1) = axis_image(kx, self.dimensions_m[0], source[0]);
            let ry = n - kx.abs();
            for ky in -ry..=ry {
                let (y, wy0, wy1) = axis_image(ky, self.dimensions_m[1], source[1]);
                let rz = ry - ky.abs();
                for kz in -rz..=rz {
                    let (z, wz0, wz1) = axis_image(kz, self.dimensions_m[2], source[2]);
                    let counts = [wx0, wx1, wy0, wy1, wz0, wz1];
                    let mut reflection = 1.0;
                    for (b, c) in beta.iter().zip(counts) {
                        reflection *= power(*b, c);
                    }
                    out.push(Image {
                        position: [x, y, z],
                        reflection,
                        order: (kx.abs() + ky.abs() + kz.abs()) as usize,
                    });
                }
            }
        }
        out
    }

    /// Sabine RT60 = 24 ln10 / c · V / Σ S α
    pub fn sabine_rt60_s(&self) -> f64 {
        let mut absorption = 0.0;
        for (s, a) in self.areas().iter().zip(self.alpha) {
            absorption += s * a;
        }
        24.0 * ln(10.0) / SOUND_SPEED * self.volume() / absorption
    }

    /// Eyring RT60 = 24 ln10 / c · V / (−S ln(1 − ᾱ))
    pub fn eyring_rt60_s(&self) -> f64 {
        let (mut s, mut absorption) = (0.0, 0.0);
        for (area, a) in self.areas().iter().zip(self.alpha) {
            s += area;
            absorption += area * a;
        }
        let mean = absorption / s;
        if mean >= 1.0 {
            return 0.0;
        }
        24.0 * ln(10.0) / SOUND_SPEED * self.volume() / (-s * ln(1.0 - mean))
    }
}

/// 샘플링된 RIR. `h[i]`의 시각은 (i − lead)/fs다.
#[derive(Debug, Clone, PartialEq)]
pub struct Rir {
    pub lead: usize,
    pub h: Vec<f64>,
}

/// 창 sinc 분수 지연 탭: 지연 μ 표본에 놓인 단위 임펄스의 표본 n 값
pub fn delay_tap(n: f64, mu: f64) -> f64 {
    let x = n - mu;
    let l = SINC_HALF as f64;
    if x.abs() > l {
        return 0.0;
    }
    let sinc = if x == 0.0 {
        1.0
    } else {
        sin(PI * x) / (PI * x)
    };
    sinc * 0.5 * (1.0 + cos(PI * x / l))
}

/// RIR을 만들 때의 선택
#[derive(Debug, Clone, Copy)]
pub struct RirOptions {
    pub fs: f64,
    /// 지연에서 뺄 기준 거리 [m](음원 신호가 이미 그 거리의 전파를 품을 때). 0이면 절대 시각.
    pub ref_distance_m: f64,
    /// 진폭 분자: 자유 음장 그린 함수는 1/(4π), 기준 거리 신호의 거리 감쇠는 R_ref
    pub numerator: f64,
    /// 이 시각보다 늦게 오는 이미지는 버린다(None이면 전부)
    pub max_time_s: Option<f64>,
}

impl RirOptions {
    pub fn green(fs: f64) -> Self {
        RirOptions {
            fs,
            ref_distance_m: 0.0,
            numerator: 1.0 / (4.0 * PI),
            max_time_s: None,
        }
    }
}

/// 이미지 하나의 지연[s]과 진폭(분수 지연 전). `gain`은 마이크에서 이미지 쪽 단위 벡터의 지향성 이득이다.
pub fn image_arrival(
    room: &Room,
    image: &Image,
    mic: [f64; 3],
    gain: &dyn Fn([f64; 3]) -> f64,
    opts: &RirOptions,
) -> (f64, f64) {
    let v = [
        image.position[0] - mic[0],
        image.position[1] - mic[1],
        image.position[2] - mic[2],
    ];
    let r = sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
    let unit = [v[0] / r, v[1] / r, v[2] / r];
    let amp =
        opts.numerator * image.reflection * gain(unit) * exp(-room.air_absorption_np_per_m * r) / r;
    ((r - opts.ref_distance_m) / SOUND_SPEED, amp)
}

/// 음원 → 마이크 RIR(이미지마다 창 sinc 분수 지연, 이미지 순서대로 더한다).
pub fn rir(
    room: &Room,
    source: [f64; 3],
    mic: [f64; 3],
    gain: &dyn Fn([f64; 3]) -> f64,
    opts: &RirOptions,
) -> Rir {
    let l = SINC_HALF as f64;
    let lead = (opts.ref_distance_m / SOUND_SPEED * opts.fs).ceil() as usize + SINC_HALF + 1;
    let mut h: Vec<f64> = Vec::new();
    for image in room.images(source) {
        let (t, amp) = image_arrival(room, &image, mic, gain, opts);
        if amp == 0.0 || opts.max_time_s.is_some_and(|m| t > m + l / opts.fs) {
            continue;
        }
        let mu = t * opts.fs;
        let first = (mu - l).ceil();
        let last = (mu + l).floor();
        let end = (last as i64 + lead as i64 + 1).max(0) as usize;
        if h.len() < end {
            h.resize(end, 0.0);
        }
        let mut n = first;
        while n <= last {
            let i = n as i64 + lead as i64;
            if i >= 0 {
                h[i as usize] += amp * delay_tap(n, mu);
            }
            n += 1.0;
        }
    }
    Rir { lead, h }
}

/// 선형 컨볼루션(길이 x + h − 1, 0을 채운 FFT)
pub fn convolve(x: &[f64], h: &[f64]) -> Vec<f64> {
    if x.is_empty() || h.is_empty() {
        return Vec::new();
    }
    let len = x.len() + h.len() - 1;
    let n = len.next_power_of_two();
    let (mut ar, mut ai) = (vec![0.0; n], vec![0.0; n]);
    let (mut br, mut bi) = (vec![0.0; n], vec![0.0; n]);
    ar[..x.len()].copy_from_slice(x);
    br[..h.len()].copy_from_slice(h);
    fft(&mut ar, &mut ai);
    fft(&mut br, &mut bi);
    // 곱한 뒤 켤레를 취해 같은 순방향 FFT로 역변환한다: ifft(z) = conj(fft(conj(z)))/n
    for i in 0..n {
        let (re, im) = (ar[i] * br[i] - ai[i] * bi[i], ar[i] * bi[i] + ai[i] * br[i]);
        ar[i] = re;
        ai[i] = -im;
    }
    fft(&mut ar, &mut ai);
    ar.truncate(len);
    for v in &mut ar {
        *v /= n as f64;
    }
    ar
}

/// 슈뢰더 감쇠 진단
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Decay {
    /// 0 ~ −10 dB 회귀로 잰 EDT [s]
    pub edt_s: Option<f64>,
    /// −5 ~ −25 dB 회귀(T20 × 3)로 잰 RT60 [s]
    pub rt60_s: Option<f64>,
}

/// EDC를 최대 |h| 표본부터 잰다(직접음이 가장 크다고 본다). 차수 절단 때문에 꼬리가 짧아질 수 있다.
pub fn decay(h: &[f64], fs: f64) -> Decay {
    let start = h
        .iter()
        .enumerate()
        .fold(
            (0, 0.0f64),
            |(i, m), (j, v)| if v.abs() > m { (j, v.abs()) } else { (i, m) },
        )
        .0;
    let h = &h[start..];
    let mut edc = vec![0.0; h.len()];
    let mut acc = 0.0;
    for i in (0..h.len()).rev() {
        acc += h[i] * h[i];
        edc[i] = acc;
    }
    if acc == 0.0 {
        return Decay {
            edt_s: None,
            rt60_s: None,
        };
    }
    let db: Vec<f64> = edc.iter().map(|e| 10.0 * log10(e / acc)).collect();
    // [hi, lo] dB 구간(처음 hi 아래로 내려간 뒤부터 처음 lo 아래까지)을 직선 회귀해 −60 dB 시간으로 바꾼다.
    let fit = |hi: f64, lo: f64| -> Option<f64> {
        let a = db.iter().position(|d| *d <= hi)?;
        let b = db.iter().position(|d| *d < lo)?;
        if b < a + 2 {
            return None;
        }
        let (mut st, mut sd, mut stt, mut std, mut m) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, d) in db.iter().enumerate().take(b).skip(a) {
            let t = i as f64 / fs;
            st += t;
            sd += d;
            stt += t * t;
            std += t * d;
            m += 1.0;
        }
        let slope = (m * std - st * sd) / (m * stt - st * st);
        (slope < 0.0).then(|| -60.0 / slope)
    };
    Decay {
        edt_s: fit(0.0, -10.0),
        rt60_s: fit(-5.0, -25.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_images_reflect_the_right_walls() {
        // k=1: x=L 거울상 2L − x, k=−1: x=0 거울상 −x, k=2: 2L + x(양쪽 한 번씩)
        assert_eq!(axis_image(0, 5.0, 2.0), (2.0, 0, 0));
        assert_eq!(axis_image(1, 5.0, 2.0), (8.0, 0, 1));
        assert_eq!(axis_image(-1, 5.0, 2.0), (-2.0, 1, 0));
        assert_eq!(axis_image(2, 5.0, 2.0), (12.0, 1, 1));
        assert_eq!(axis_image(-2, 5.0, 2.0), (-8.0, 1, 1));
        assert_eq!(axis_image(3, 5.0, 2.0), (18.0, 1, 2));
        assert_eq!(axis_image(-3, 5.0, 2.0), (-12.0, 2, 1));
    }

    #[test]
    fn convolution_matches_direct_sum() {
        let x = [1.0, -2.0, 0.5, 3.0];
        let h = [0.25, 0.0, -1.0];
        let y = convolve(&x, &h);
        let mut z = vec![0.0; 6];
        for (i, a) in x.iter().enumerate() {
            for (j, b) in h.iter().enumerate() {
                z[i + j] += a * b;
            }
        }
        for (a, b) in y.iter().zip(&z) {
            assert!((a - b).abs() < 1e-14, "{y:?} {z:?}");
        }
    }

    #[test]
    fn image_count_is_octahedral() {
        let room = RoomPreset::PracticeRoom.defaults();
        let r = Room {
            dimensions_m: room.0,
            alpha: room.1.alphas(),
            max_order: 3,
            air_absorption_np_per_m: 0.0,
        };
        // (2N+1)(2N²+2N+3)/3, N=3 → 63
        assert_eq!(r.images([1.0, 1.0, 1.0]).len(), 63);
    }
}
