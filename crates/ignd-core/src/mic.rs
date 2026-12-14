//! Recording Engine(G4-2, 기획서 9절 REC-01~04): 방 안의 가상 마이크.
//!
//! - 음원: 윗막과 아랫막을 각자의 중심에 놓인 무지향 점 음원으로 본다. 음원 신호는 Dry 경로의 막별 축상
//!   기여(기준 거리 R_ref에서의 음압)다. Dry 기여는 이미 막마다 바깥면 극성(바깥으로 움직이면 양의 음압,
//!   윗막은 위·아랫막은 아래)이라 그대로 쓴다.
//! - 트랙: Σ_막 Σ_이미지 β·g(θ)·exp(−a r)·(R_ref/r)·s(t − (r − R_ref)/c). θ는 마이크 축과 마이크→이미지
//!   방향 사이의 각, g는 omni 1, cardioid (1 + cos θ)/2, figure8 cos θ.
//! - 근사: 헤드 크기에 따른 지향성, 근거리장, 쉘 회절, 막 사이 음향 단락, 마이크 주파수 응답은 없다.
use crate::math::{exp, ln, sqrt};
use crate::room::{convolve, decay, rir, Decay, RirOptions, Room};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 마이크 트랙의 0 dBFS [Pa] = 160 dB SPL(콘솔 게인 선택). 처음(G4-2)은 1000 Pa였으나, 근접 마이크에서
/// 10 m/s 타격이 1000 Pa를 넘어(방향 전환 P3, 최대 약 1130 Pa) 2000 Pa로 올렸다. 넘으면 오류다(자르지 않음).
pub const FULL_SCALE_PA: f64 = 2000.0;
/// 마이크 수 상한
pub const MAX_MICS: usize = 16;
/// 마이크가 방 벽에서 떨어져야 하는 거리 [m]
pub const WALL_MARGIN_M: f64 = 0.01;
/// 마이크가 막 중심에서 떨어져야 하는 거리 [m](점 음원 1/r의 특이점 방어)
pub const MIN_SOURCE_DISTANCE_M: f64 = 0.02;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    Omni,
    Cardioid,
    Figure8,
}

impl Pattern {
    /// 마이크 축과 입사 방향 사이 각의 코사인에 대한 이득
    pub fn gain(self, cos_theta: f64) -> f64 {
        match self {
            Pattern::Omni => 1.0,
            Pattern::Cardioid => 0.5 * (1.0 + cos_theta),
            Pattern::Figure8 => cos_theta,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MicSpec {
    /// 트랙 파일 이름에 쓴다(`out.<id>.wav`): 영숫자·`_`·`-` 1–32자, `mix` 금지, 대소문자 무시 중복 금지
    pub id: String,
    pub position_m: [f64; 3],
    /// 마이크가 겨누는 방향(크기는 무시, 영벡터 금지)
    pub direction: [f64; 3],
    pub pattern: Pattern,
    /// 콘솔의 위상 반전(Ø). 참이면 이 마이크의 채널(트랙과 믹스 입력)을 부호 반전한다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub invert_polarity: bool,
}

impl MicSpec {
    /// 단위 축 벡터
    pub fn axis(&self) -> Result<[f64; 3], String> {
        let d = self.direction;
        let n = sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
        if !(n.is_finite() && n > 1e-9) {
            return Err(format!(
                "마이크 {}: direction은 0이 아닌 유한한 벡터여야 합니다",
                self.id
            ));
        }
        Ok([d[0] / n, d[1] / n, d[2] / n])
    }

    /// 마이크→음원 단위 벡터에 대한 지향성 이득
    pub fn gain(&self) -> Result<impl Fn([f64; 3]) -> f64, String> {
        let a = self.axis()?;
        let pattern = self.pattern;
        Ok(move |u: [f64; 3]| pattern.gain(a[0] * u[0] + a[1] * u[1] + a[2] * u[2]))
    }
}

/// 파일 이름으로 쓸 수 있는 마이크 id인지
pub fn check_id(id: &str) -> Result<(), String> {
    let ok = (1..=32).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !id.eq_ignore_ascii_case("mix");
    if ok {
        Ok(())
    } else {
        Err(format!(
            "마이크 id {id:?}: 영숫자·_·- 1–32자여야 하고 mix는 쓸 수 없습니다"
        ))
    }
}

/// 점 음원 하나(방 좌표, 기준 거리 R_ref의 음압 신호)
#[derive(Debug, Clone)]
pub struct Source {
    pub position: [f64; 3],
    pub signal: Vec<f64>,
    pub ref_distance_m: f64,
}

/// 마이크 하나의 트랙(길이 `len`, 렌더 길이 뒤의 잔향은 자른다).
pub fn record(
    room: &Room,
    sources: &[Source],
    mic: &MicSpec,
    fs: f64,
    len: usize,
) -> Result<Vec<f64>, String> {
    let gain = mic.gain()?;
    let mut track = vec![0.0; len];
    for s in sources {
        let opts = RirOptions {
            fs,
            ref_distance_m: s.ref_distance_m,
            numerator: s.ref_distance_m,
            max_time_s: Some(len as f64 / fs),
        };
        let r = rir(room, s.position, mic.position_m, &gain, &opts);
        let y = convolve(&s.signal, &r.h);
        for (n, v) in track.iter_mut().enumerate() {
            if let Some(x) = y.get(n + r.lead) {
                *v += x;
            }
        }
    }
    if mic.invert_polarity {
        for v in track.iter_mut() {
            *v = -*v;
        }
    }
    Ok(track)
}

/// 감쇠(EDT/RT60)를 재는 최소 거리 [m]. 더 가까운 마이크는 직접음이 RIR을 지배해 의미가 없어 재지 않는다.
pub const DECAY_MIN_DISTANCE_M: f64 = 1.0;

/// 마이크 트랙의 진단: 막 중심까지 거리, 직접음 지연, 윗막 음원 RIR(지향성 포함, 차수 전부)의 감쇠.
/// 감쇠는 윗막에서 `DECAY_MIN_DISTANCE_M` 이상 떨어진 마이크만 잰다(가까우면 None).
#[derive(Debug, Clone, Serialize)]
pub struct MicDiagnostics {
    pub batter_distance_m: f64,
    pub resonant_distance_m: f64,
    pub batter_direct_delay_ms: f64,
    pub resonant_direct_delay_ms: f64,
    pub rir_decay: Option<Decay>,
}

pub fn diagnostics(
    room: &Room,
    sources: &[Source],
    mic: &MicSpec,
    fs: f64,
) -> Result<MicDiagnostics, String> {
    let gain = mic.gain()?;
    let dist = |p: [f64; 3]| {
        let d = [
            p[0] - mic.position_m[0],
            p[1] - mic.position_m[1],
            p[2] - mic.position_m[2],
        ];
        sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
    };
    let (db, dr) = (dist(sources[0].position), dist(sources[1].position));
    let c = crate::radiation::SOUND_SPEED;
    let rir_decay = (db >= DECAY_MIN_DISTANCE_M).then(|| {
        let r = rir(
            room,
            sources[0].position,
            mic.position_m,
            &gain,
            &RirOptions::green(fs),
        );
        decay(&r.h, fs)
    });
    Ok(MicDiagnostics {
        batter_distance_m: db,
        resonant_distance_m: dr,
        batter_direct_delay_ms: db / c * 1e3,
        resonant_direct_delay_ms: dr / c * 1e3,
        rir_decay,
    })
}

/// 믹스: Σ 10^(dB/20)·트랙(극성 그대로)
pub fn mix(tracks: &[(String, Vec<f64>)], gains_db: &BTreeMap<String, f64>) -> Vec<f64> {
    let len = tracks.first().map_or(0, |t| t.1.len());
    let mut out = vec![0.0; len];
    for (id, x) in tracks {
        if let Some(db) = gains_db.get(id) {
            let g = exp(db / 20.0 * ln(10.0));
            for (o, v) in out.iter_mut().zip(x) {
                *o += g * v;
            }
        }
    }
    out
}

/// 드럼과 마이크의 배치 검사. `center`는 윗막 중심, 아랫막은 그 아래 `depth`.
pub fn check_layout(
    room: &Room,
    center: [f64; 3],
    radius: f64,
    depth: f64,
    mics: &[MicSpec],
) -> Result<(), String> {
    let [lx, ly, lz] = room.dimensions_m;
    let m = WALL_MARGIN_M;
    let fits = center.iter().all(|v| v.is_finite())
        && center[0] - radius >= m
        && center[0] + radius <= lx - m
        && center[1] - radius >= m
        && center[1] + radius <= ly - m
        && center[2] - depth >= m
        && center[2] <= lz - m;
    if !fits {
        return Err(format!(
            "instrument.position_m {center:?}: 드럼(반지름 {radius} m, 깊이 {depth} m)이 방 {:?} 안에 {m} m 이상 떨어져 들어가야 합니다",
            room.dimensions_m
        ));
    }
    if mics.is_empty() || mics.len() > MAX_MICS {
        return Err(format!("microphones는 1–{MAX_MICS}개여야 합니다"));
    }
    let mut seen: Vec<String> = Vec::new();
    for mic in mics {
        check_id(&mic.id)?;
        let lower = mic.id.to_ascii_lowercase();
        if seen.contains(&lower) {
            return Err(format!(
                "마이크 id {:?}가 두 번 있습니다(대소문자 무시)",
                mic.id
            ));
        }
        seen.push(lower);
        mic.axis()?;
        let p = mic.position_m;
        if !room.contains(p, m) {
            return Err(format!(
                "마이크 {}: position_m {p:?}이 방 {:?} 안에 벽에서 {m} m 이상 떨어져 있어야 합니다",
                mic.id, room.dimensions_m
            ));
        }
        let (dx, dy) = (p[0] - center[0], p[1] - center[1]);
        let r = sqrt(dx * dx + dy * dy);
        if r <= radius + 0.005 && p[2] >= center[2] - depth - 0.005 && p[2] <= center[2] + 0.005 {
            return Err(format!("마이크 {}: 드럼 몸통 안에 있습니다", mic.id));
        }
        for (name, z) in [("윗막", center[2]), ("아랫막", center[2] - depth)] {
            let dz = p[2] - z;
            if sqrt(r * r + dz * dz) < MIN_SOURCE_DISTANCE_M {
                return Err(format!(
                    "마이크 {}: {name} 중심에서 {MIN_SOURCE_DISTANCE_M} m 이상 떨어져야 합니다",
                    mic.id
                ));
            }
        }
    }
    Ok(())
}
