//! 스네어 작업 명세(G1, schema "0.2-g1"). 모르는 필드는 거부한다. 러그 하중 대신 장력을 N/m로 직접 받는다
//! (러그 하중을 장력으로 바꾸는 보정값이 아직 없다, 1.1절).
use crate::air::AirVolume;
use crate::mic::MicSpec;
use crate::performance::{Performance, Strike, Switch};
use crate::radiation::DRY_DISTANCE_M;
use crate::room::{Room, RoomSpec};
use crate::snare::{Head, Params, Wire};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA_VERSION: &str = "0.2-g1";
/// 한 번에 계산할 수 있는 막 노드 수와 노드·스텝의 상한(수치 방어선이며 물성 제한이 아니다)
pub const MAX_NODES: usize = 1_500_000;
pub const MAX_NODE_STEPS: f64 = 2.0e11;
/// 연구용 프리셋의 3차원 공기 칸 수와 칸·스텝의 상한(수치 방어선, 막 노드와 따로 센다)
pub const MAX_AIR_CELLS: f64 = 4.0e6;
pub const MAX_AIR_CELL_STEPS: f64 = 2.0e11;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// 실존 가능한 범위만 받는다(범위는 내가 정한 값이며 물성 DB가 아니다).
    Realistic,
    /// 물성·치수 제한을 풀고 수치 방어선만 유지한다.
    Unhinged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// 내부 48 kHz, 고역 에일리어싱이 남는다.
    Draft,
    /// 내부 96 kHz → 48 kHz
    Production,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnareSpec {
    pub schema_version: String,
    pub mode: Mode,
    pub instrument: Instrument,
    pub performance: Vec<Event>,
    pub render: RenderSettings,
    /// 방(G4-1). 있으면 `microphones`와 `instrument.position_m`이 필요하다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<RoomSpec>,
    /// 가상 마이크(G4-2). 트랙은 `out.<id>.wav`로 나온다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub microphones: Option<Vec<MicSpec>>,
    /// 선택적 믹스: 마이크 id → 이득 [dB]. 있으면 `out.mix.wav`가 나온다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mix: Option<BTreeMap<String, f64>>,
}

/// 방·마이크 배치를 검사하고 푼 결과
#[derive(Debug, Clone)]
pub struct RecordingSetup {
    pub room: Room,
    /// 윗막 중심 [m]
    pub batter_center_m: [f64; 3],
    /// 아랫막 중심 [m]
    pub resonant_center_m: [f64; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instrument {
    pub id: String,
    /// "membrane.snare"
    #[serde(rename = "type")]
    pub kind: String,
    pub diameter_m: f64,
    pub depth_m: f64,
    pub batter: HeadSpec,
    pub resonant: HeadSpec,
    pub strainer: StrainerSpec,
    /// 방 안의 윗막 중심 [x, y, z] [m](z 위). `room`이 있을 때만 쓴다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_m: Option<[f64; 3]>,
    /// 막 손실 모델. 없으면 legacy(기본 B0, B1)다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_damping: Option<HeadDamping>,
}

/// 막 손실 모델(−σ0∂t + σ1∂tΔ)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadDamping {
    /// 기본 모드 감쇠 추정값 B0, B1(`membrane::DAMPING_B0/B1`)
    Legacy,
    /// 문헌의 시뮬레이션 값 σ0 = 20 /s, σ1 = 5.0e-4 m²/s(연구용 프리셋과 같음)
    Literature,
}

impl HeadDamping {
    /// 문헌 막 손실 (σ0 [1/s], σ1 [m²/s])
    pub const LITERATURE: (f64, f64) = (20.0, 5.0e-4);

    pub fn head_loss(self) -> Option<(f64, f64)> {
        match self {
            HeadDamping::Legacy => None,
            HeadDamping::Literature => Some(Self::LITERATURE),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadSpec {
    /// 기준 장력 [N/m]. `lug_tensions_n_per_m`이 있으면 8러그 평균과 같아야 한다.
    pub tension_n_per_m: f64,
    pub area_density_kg_m2: f64,
    /// 8러그의 경계 장력 [N/m](G3, SN-03). 러그 m은 각도 2πm/8(x = 와이어 방향에서 시작). 없으면 균일 장력.
    /// 볼트 회전량·토크가 아니라 경계의 장력이다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lug_tensions_n_per_m: Option<[f64; 8]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrainerSpec {
    pub engaged: bool,
    pub wire_count: usize,
    pub wire_tension_n: f64,
    pub wire_density_kg_m: f64,
    pub wire_length_m: f64,
    pub preload_m: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Strike {
        time_s: f64,
        /// 반지름으로 나눈 타격점 [x, y]. x는 와이어 방향이다.
        position_normalized: [f64; 2],
        speed_m_s: f64,
    },
    SetStrainer {
        time_s: f64,
        engaged: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderSettings {
    pub sample_rate_hz: u32,
    pub duration_s: f64,
    pub quality: Quality,
    /// 연구용 프리셋(게이트 미통과). 없으면 기본 경로이고 manifest에도 적히지 않는다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<Preset>,
}

/// 이름 붙은 연구용 구성(experiments/log.md "정리 4"). 모델과 듣는 자리만 정하고 악기의 물성은 바꾸지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// 막 손실 문헌의 시뮬레이션 값, 안팎 3차원 공기(성긴 8층)와 점성, 가상 근접 마이크의 믹스.
    /// 연주 엔진으로 풀어 연타, 스트레이너 전환, 예압을 받는다.
    ResearchCloseMic,
}

impl Preset {
    pub fn name(self) -> &'static str {
        match self {
            Preset::ResearchCloseMic => "research_close_mic",
        }
    }

    /// 윗마이크, 아랫마이크의 자리 (x, y, 윗막 위 높이) [m]
    pub fn mics(self, radius_m: f64, depth_m: f64) -> [[f64; 3]; 2] {
        match self {
            Preset::ResearchCloseMic => [
                [0.7 * radius_m, 0.0, 0.05],
                [0.7 * radius_m, 0.0, -depth_m - 0.05],
            ],
        }
    }

    /// 0 dBFS의 음압 [Pa]. 근접 마이크는 Dry보다 커서 따로 둔다.
    pub const FULL_SCALE_PA: f64 = 1000.0;
    pub const STATUS: &'static str = "게이트 미통과, 연구용";
    pub const SIGNAL: &'static str =
        "가상 근접 마이크 믹스(윗마이크 - 아랫마이크, 공기장의 압력), Dry 아님";
}

fn check(name: &str, v: f64, lo: f64, hi: f64) -> Result<(), String> {
    if v.is_finite() && v >= lo && v <= hi {
        Ok(())
    } else {
        Err(format!("{name}={v}이(가) 허용 범위 [{lo}, {hi}] 밖입니다"))
    }
}

impl SnareSpec {
    /// `unhinged`가 참이면 명세의 mode보다 우선해 물성·치수 제한을 푼다.
    pub fn from_json(text: &str, unhinged: bool) -> Result<Self, String> {
        let mut spec: SnareSpec =
            serde_json::from_str(text).map_err(|e| format!("spec 파싱 실패: {e}"))?;
        if unhinged {
            spec.mode = Mode::Unhinged;
        }
        spec.validate()?;
        Ok(spec)
    }

    pub fn fs(&self) -> f64 {
        match self.render.quality {
            Quality::Draft => 48_000.0,
            Quality::Production => 96_000.0,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "schema_version은 {SCHEMA_VERSION}이어야 합니다: {}",
                self.schema_version
            ));
        }
        if self.instrument.kind != "membrane.snare" {
            return Err(format!("미구현 악기입니다: {}", self.instrument.kind));
        }
        if self.render.sample_rate_hz != 48_000 {
            return Err("sample_rate_hz는 48000만 지원합니다".into());
        }
        let i = &self.instrument;
        let s = &i.strainer;
        check("duration_s", self.render.duration_s, 0.05, 30.0)?;
        // 수치 방어선: 어떤 모드에서도 양수이고 유한해야 한다.
        let positive = f64::MIN_POSITIVE;
        for (name, v) in [
            ("diameter_m", i.diameter_m),
            ("depth_m", i.depth_m),
            ("batter.tension_n_per_m", i.batter.tension_n_per_m),
            ("batter.area_density_kg_m2", i.batter.area_density_kg_m2),
            ("resonant.tension_n_per_m", i.resonant.tension_n_per_m),
            ("resonant.area_density_kg_m2", i.resonant.area_density_kg_m2),
            ("strainer.wire_tension_n", s.wire_tension_n),
            ("strainer.wire_density_kg_m", s.wire_density_kg_m),
            ("strainer.wire_length_m", s.wire_length_m),
        ] {
            check(name, v, positive, 1e12)?;
        }
        check("strainer.preload_m", s.preload_m, 0.0, 1.0)?;
        check("strainer.wire_count", s.wire_count as f64, 1.0, 1e4)?;
        for (name, h) in [("batter", &i.batter), ("resonant", &i.resonant)] {
            if let Some(lugs) = &h.lug_tensions_n_per_m {
                for (m, t) in lugs.iter().enumerate() {
                    check(
                        &format!("{name}.lug_tensions_n_per_m[{m}]"),
                        *t,
                        positive,
                        1e12,
                    )?;
                    if self.mode == Mode::Realistic {
                        check(
                            &format!("{name}.lug_tensions_n_per_m[{m}]"),
                            *t,
                            500.0,
                            10_000.0,
                        )?;
                    }
                }
                let mean = crate::tension::lug_mean(lugs);
                if (mean - h.tension_n_per_m).abs() > 1e-9 * mean {
                    return Err(format!(
                        "{name}.tension_n_per_m({})은 8러그 평균({mean})과 같아야 합니다",
                        h.tension_n_per_m
                    ));
                }
            }
        }
        if self.mode == Mode::Realistic {
            check("diameter_m", i.diameter_m, 0.2, 0.42)?;
            check("depth_m", i.depth_m, 0.05, 0.3)?;
            for (name, h) in [("batter", &i.batter), ("resonant", &i.resonant)] {
                check(
                    &format!("{name}.tension_n_per_m"),
                    h.tension_n_per_m,
                    500.0,
                    10_000.0,
                )?;
                check(
                    &format!("{name}.area_density_kg_m2"),
                    h.area_density_kg_m2,
                    0.05,
                    1.0,
                )?;
            }
            check("strainer.wire_count", s.wire_count as f64, 4.0, 42.0)?;
            check("strainer.wire_tension_n", s.wire_tension_n, 0.5, 100.0)?;
            check(
                "strainer.wire_density_kg_m",
                s.wire_density_kg_m,
                5e-4,
                2e-2,
            )?;
            check("strainer.wire_length_m", s.wire_length_m, 0.1, i.diameter_m)?;
            check("strainer.preload_m", s.preload_m, 0.0, 2e-3)?;
        }
        let limit = 1.0 - 2.0 * crate::contact::TIP_CONTACT_RADIUS_M / i.diameter_m;
        let mut strikes = 0;
        for e in &self.performance {
            match e {
                Event::Strike {
                    time_s,
                    position_normalized: [x, y],
                    speed_m_s,
                } => {
                    strikes += 1;
                    check("strike.time_s", *time_s, 0.0, self.render.duration_s)?;
                    // 연주 엔진은 round(t·fs)번째 스텝에 타격을 시작한다. 마지막 스텝 뒤면 한 번도 치지 않는다.
                    if (time_s * self.fs()).round() >= (self.render.duration_s * self.fs()).round()
                    {
                        return Err(format!(
                            "타격 시각 {time_s} s가 렌더 끝({} s)의 마지막 스텝 뒤라 타격이 실행되지 않습니다",
                            self.render.duration_s
                        ));
                    }
                    check("strike.speed_m_s", *speed_m_s, 0.01, 30.0)?;
                    let r = crate::math::hypot(*x, *y);
                    if !(r.is_finite() && r < limit) {
                        return Err(format!(
                            "타격점의 팁이 막 안에 들어오지 않습니다: r/R = {r}, 한도 {limit}"
                        ));
                    }
                }
                Event::SetStrainer { time_s, .. } => {
                    check("set_strainer.time_s", *time_s, 0.0, self.render.duration_s)?;
                }
            }
        }
        if strikes == 0 {
            return Err("타격 이벤트가 하나도 없습니다".into());
        }
        if self.render.preset.is_some() {
            self.check_preset()?;
        }
        if self.render.preset.is_some() && self.instrument.head_damping.is_some() {
            return Err(
                "연구용 프리셋은 이미 문헌 막 손실을 씁니다. instrument.head_damping을 빼세요"
                    .into(),
            );
        }
        self.recording_setup()?;
        let nodes = self.node_estimate();
        if nodes > MAX_NODES as f64 {
            return Err(format!(
                "막 격자가 너무 큽니다: 약 {nodes:.0} 노드 (상한 {MAX_NODES}). draft로 낮추거나 막을 줄이세요"
            ));
        }
        let work = nodes * self.fs() * self.render.duration_s;
        if work > MAX_NODE_STEPS {
            return Err(format!(
                "계산량이 너무 큽니다: 노드·스텝 {work:.1e} (상한 {MAX_NODE_STEPS:e})"
            ));
        }
        self.check_preset_air()
    }

    /// 방·마이크·믹스 검사. 방이 없으면 None(그때 microphones, mix, position_m은 쓸 수 없다).
    pub fn recording_setup(&self) -> Result<Option<RecordingSetup>, String> {
        let i = &self.instrument;
        let Some(room) = &self.room else {
            if self.microphones.is_some() || self.mix.is_some() {
                return Err("microphones와 mix는 room과 함께만 쓸 수 있습니다".into());
            }
            if i.position_m.is_some() {
                return Err("instrument.position_m은 room과 함께만 쓸 수 있습니다".into());
            }
            return Ok(None);
        };
        if self.render.preset.is_some() {
            return Err("room/microphones는 연구용 프리셋과 함께 쓸 수 없습니다".into());
        }
        let room = room.resolve(self.mode == Mode::Realistic)?;
        let center = i
            .position_m
            .ok_or("room이 있으면 instrument.position_m(윗막 중심)이 필요합니다")?;
        let mics = self
            .microphones
            .as_deref()
            .ok_or("room이 있으면 microphones가 필요합니다")?;
        crate::mic::check_layout(&room, center, 0.5 * i.diameter_m, i.depth_m, mics)?;
        if let Some(mix) = &self.mix {
            if mix.is_empty() {
                return Err("mix는 비울 수 없습니다".into());
            }
            for (id, db) in mix {
                if !mics.iter().any(|m| &m.id == id) {
                    return Err(format!("mix의 {id:?}는 microphones에 없는 id입니다"));
                }
                check(&format!("mix.{id}"), *db, -60.0, 24.0)?;
            }
        }
        Ok(Some(RecordingSetup {
            room,
            batter_center_m: center,
            resonant_center_m: [center[0], center[1], center[2] - i.depth_m],
        }))
    }

    /// 프리셋의 3차원 공기: 렌더와 같은 검사(막 결합 안정, 격자, 점성, 마이크)와 칸·스텝 예산.
    fn check_preset_air(&self) -> Result<(), String> {
        let (Some(preset), Some(p)) = (self.render.preset, self.preset_params()) else {
            return Ok(());
        };
        let k = 1.0 / self.fs();
        let mics = preset.mics(p.radius_m, p.depth_m);
        let Some(g) = crate::snare::check_air(&p, k, 0.0, &mics)? else {
            return Ok(());
        };
        let cells = g.cells();
        if cells > MAX_AIR_CELLS {
            return Err(format!(
                "3차원 공기 격자가 너무 큽니다: 약 {cells:.0} 칸 (상한 {MAX_AIR_CELLS:e})"
            ));
        }
        let work = cells * self.fs() * self.render.duration_s;
        if work > MAX_AIR_CELL_STEPS {
            return Err(format!(
                "3차원 공기의 계산량이 너무 큽니다: 칸·스텝 {work:.1e} (상한 {MAX_AIR_CELL_STEPS:e})"
            ));
        }
        Ok(())
    }

    /// 연구용 프리셋이 받는 범위: production 품질. 예압은 받는다(Stage 2 B, 한계는 `preset_approximations`).
    fn check_preset(&self) -> Result<(), String> {
        if self.render.quality != Quality::Production {
            return Err("연구용 프리셋은 production 품질에서만 씁니다".into());
        }
        Ok(())
    }

    /// 프리셋의 연주 엔진 설정(연타·전환은 `score()`). 프리셋이 없으면 None.
    pub fn preset_params(&self) -> Option<Params> {
        self.render.preset?;
        Some(Params {
            head_loss: Some(HeadDamping::LITERATURE),
            air_viscosity_m: 2.0e-6,
            air_volume: Some(AirVolume {
                inside: true,
                outside: true,
                margin_m: 0.12,
                absorbing: true,
                layers: Some(8),
                graded: false,
                wall_mass: true,
            }),
            ..self.params()
        })
    }

    /// 두 막의 노드 수 추정: 원 넓이 ÷ 격자 넓이(CFL 한계 격자). 프리셋의 3차원 공기는 `check_preset_air`가 따로 센다.
    fn node_estimate(&self) -> f64 {
        let k = 1.0 / self.fs();
        let r = 0.5 * self.instrument.diameter_m;
        let one = |h: &HeadSpec| {
            let c2 = h.tension_n_per_m / h.area_density_kg_m2;
            let cell = c2 * k * k * 2.0;
            crate::math::PI * r * r / cell
        };
        one(&self.instrument.batter) + one(&self.instrument.resonant)
    }

    pub fn params(&self) -> Params {
        let i = &self.instrument;
        let head = |h: &HeadSpec| Head {
            tension_n_per_m: h.tension_n_per_m,
            area_density_kg_m2: h.area_density_kg_m2,
        };
        Params {
            radius_m: 0.5 * i.diameter_m,
            depth_m: i.depth_m,
            batter: head(&i.batter),
            resonant: head(&i.resonant),
            wire: Wire {
                count: i.strainer.wire_count,
                tension_n: i.strainer.wire_tension_n,
                density_kg_m: i.strainer.wire_density_kg_m,
                length_m: i.strainer.wire_length_m,
                ..Wire::default()
            },
            strainer_on: i.strainer.engaged,
            wire_preload_m: i.strainer.preload_m,
            batter_lugs: i.batter.lug_tensions_n_per_m,
            resonant_lugs: i.resonant.lug_tensions_n_per_m,
            head_loss: i.head_damping.and_then(HeadDamping::head_loss),
            fs: self.fs(),
            seconds: self.render.duration_s,
            ..Params::default()
        }
    }

    pub fn score(&self) -> Performance {
        let mut score = Performance::default();
        for e in &self.performance {
            match e {
                Event::Strike {
                    time_s,
                    position_normalized,
                    speed_m_s,
                } => score.strikes.push(Strike {
                    time_s: *time_s,
                    position: *position_normalized,
                    speed_m_s: *speed_m_s,
                }),
                Event::SetStrainer { time_s, engaged } => score.switches.push(Switch {
                    time_s: *time_s,
                    engaged: *engaged,
                }),
            }
        }
        score
    }
}

/// 연구용 프리셋의 근사 목록(기본 경로의 방사·공기·감쇠 항목을 바꿔 적는다)
pub fn preset_approximations(spec: &SnareSpec) -> Vec<String> {
    let mut out = vec![
        format!("상태: {}. 기획서의 수치 기준을 통과하지 않은 구성이며 기본값이 아님", Preset::STATUS),
        format!("신호: {}. 무지향 압력 두 점이고 실제 마이크의 지향성·근접효과·주파수 응답·스탠드·방이 없음", Preset::SIGNAL),
        "마이크: 자리(0.7R, 막에서 0.05 m)는 흔한 위치를 하나 정한 것이며 참조 녹음의 위치를 모름".into(),
        "연주: 연타와 스트레이너 전환은 연주 엔진이 풂. 렌더 시간은 3차원 공기 때문에 기본 경로보다 약 10배 이상 김".into(),
        "공기: 안팎 3차원 음향 FDTD를 성긴 8층으로 풂(칸 = 깊이/8, 높은 진동수에서 분산이 있고 어림으로 2–3 kHz 위는 정확하지 않음). 막에는 칸마다 하나로 묶음".into(),
        "공기: 쉘은 두께 0의 강체(계단 근사), 통기구 없음, 바깥 경계는 구면파 임피던스, 점성 손실은 문헌의 시뮬레이션 값".into(),
        "막 손실: 문헌의 시뮬레이션 값(저자들이 마일러로 가정한 값, 측정값이 아님). 막의 다른 손실과 쉘·림의 소리 없음".into(),
    ];
    if spec.instrument.strainer.preload_m != 0.0 {
        out.push(
            "예압: 정적 평형(공기 압력 0, 통기구가 있는 드럼이 평형에 이른 상태)에서 시작함. 예압 상태에서 레버를 전환하면 막이 되돌아가며 바뀐 부피가 통기구 없는 닫힌 3차원 공동에 정적 압력으로 쌓임(실제 드럼은 통기구로 빠짐)"
                .into(),
        );
    }
    out.extend(approximations(spec).into_iter().filter(|a| {
        !(a.starts_with("방사:")
            || a.starts_with("공기:")
            || a.starts_with("감쇠:")
            || a.starts_with("음색:")
            || a.contains("스트레이너 OFF"))
    }));
    out
}

/// manifest에 그대로 남기는 근사와 미구현 목록
pub fn approximations(spec: &SnareSpec) -> Vec<String> {
    let lugs = spec.instrument.batter.lug_tensions_n_per_m.is_some()
        || spec.instrument.resonant.lug_tensions_n_per_m.is_some();
    let mut out: Vec<String> = vec![
        "방사: 각 막을 배플에 놓인 평면 음원으로 보고 Rayleigh 적분(축상 1 m). 쉘 회절, 뒷면 단락, 아랫막이 몸통에 가려지는 것을 무시".into(),
        format!("방사: 윗막({DRY_DISTANCE_M} m)과 아랫막({DRY_DISTANCE_M} m + 깊이)의 음압을 더함(기획서가 정하지 않은 해석)"),
        "공기: 균일 압력 공동(부피만 봄), 공기 부하 질량과 방사 손실을 막에 되먹이지 않음".into(),
        if lugs {
            "막: 굽힘 강성 0, 완전 고정 경계, 작은 변위(장력 변조 없음), 8러그 장력장은 러그 경계값의 라플라스 해(등방, 편차 응력 무시)".into()
        } else {
            "막: 굽힘 강성 0, 완전 고정 경계, 작은 변위(장력 변조 없음), 균일 장력(러그별 하중 없음)".into()
        },
        "와이어: 1D 등가 현(굽힘·마찰 없음), 줄 간격은 아랫막 격자 한 칸에 딸려 감".into(),
        format!("와이어: 스트레이너 OFF는 와이어를 {} m 떨어뜨리고 레버는 {} s에 걸쳐 움직임(자료 없는 가정)",
            crate::performance::LEVER_DROP_M, crate::performance::LEVER_TIME_S),
        "접촉: 집중 질량 스틱과 원판 팁, 스틱 굽힘 없음, 접촉 강성 추정값".into(),
        if spec.instrument.head_damping == Some(HeadDamping::Literature) {
            "감쇠: 막 손실은 문헌의 시뮬레이션 값(σ0 20 /s, σ1 5.0e-4 m²/s, 저자들이 마일러로 가정한 값이며 측정값이 아님). 쉘·림·스틱 몸통의 소리 없음".into()
        } else {
            "감쇠: 모드 감쇠 추정값. 쉘·림·스틱 몸통의 소리 없음".into()
        },
        match spec.render.quality {
            Quality::Draft => "샘플레이트: 내부 48 kHz, 접촉에서 생긴 고역의 에일리어싱이 남음".into(),
            Quality::Production => "샘플레이트: 내부 96 kHz를 48 kHz로 내림(20 kHz까지 평탄)".into(),
        },
        match spec.mode {
            Mode::Realistic => "범위: realistic(범위는 개발자가 정한 값이며 물성 DB가 아님)".into(),
            Mode::Unhinged => "범위: unhinged(물성·치수 제한 없음, 수치 방어선만)".into(),
        },
        "음색: 실제 녹음과 비교해 처음 5 ms의 고역이 부족함(원인 미확인, experiments/log.md)".into(),
    ];
    if spec.room.is_some() {
        out.extend(RECORDING_APPROXIMATIONS.iter().map(|s| s.to_string()));
    }
    out
}

/// 방·마이크 트랙의 근사(room이 있을 때만 manifest에 붙는다)
pub const RECORDING_APPROXIMATIONS: [&str; 6] = [
    "공간: 직육면체 Image Source Method(Allen & Berkley), 지정 차수까지만. 후기 잔향(확산 근사), 산란, 대역별 흡음 없음. 차수 절단 때문에 잔향 꼬리가 짧음",
    "공간: 면 흡음률은 단일 대역 대표값(재질 표는 개발자가 정한 값이며 측정 DB가 아님), 반사 계수 √(1 − α)는 입사각과 무관",
    "공간: 공기 흡수는 광대역 단일값(ISO 9613-1 1 kHz, 20 °C·50 %RH), 주파수 의존 없음",
    "마이크 음원: 윗막·아랫막을 각자의 중심에 놓인 무지향 점 음원으로 봄. 음원 신호는 Dry 축상 기여(막마다 바깥면 극성: 윗막은 위, 아랫막은 아래). 헤드 크기에 따른 지향성, 근거리장, 쉘 회절, 막 사이 음향 단락 무시",
    "마이크: 이상 지향성(omni 1, cardioid (1 + cos θ)/2, figure8 cos θ), 주파수 응답·근접효과·자체 잡음 없음",
    "마이크 트랙: 렌더 길이(Dry와 같음) 뒤의 잔향은 자름. 0 dBFS = 2000 Pa(160 dB SPL). invert_polarity인 마이크는 트랙과 믹스 입력이 부호 반전된 채널(콘솔 Ø)",
];

/// 명세에 맞춘 미구현 목록. 러그·방이 없는 명세는 `NOT_IMPLEMENTED` 그대로다(기존 manifest와 바이트 일치).
pub fn not_implemented(spec: &SnareSpec) -> Vec<&'static str> {
    let lugs = spec.instrument.batter.lug_tensions_n_per_m.is_some()
        || spec.instrument.resonant.lug_tensions_n_per_m.is_some();
    let mut out: Vec<&'static str> = NOT_IMPLEMENTED
        .into_iter()
        .filter(|n| !(lugs && *n == "8러그 비균일 장력(G3)"))
        .filter(|n| !(spec.room.is_some() && *n == "공간·마이크(G4)"))
        .collect();
    if spec.room.is_some() {
        out.extend([
            "후기 잔향·산란·대역별 흡음(SP-04/05)",
            "실제 마이크 주파수 응답(REC-05)",
        ]);
    }
    out
}

/// 프리셋이 쓰는 3차원 공기를 뺀 미구현 목록
pub fn preset_not_implemented() -> Vec<&'static str> {
    NOT_IMPLEMENTED
        .into_iter()
        .filter(|n| *n != "3차원 공동 음향")
        .collect()
}

pub const NOT_IMPLEMENTED: [&str; 7] = [
    "8러그 비균일 장력(G3)",
    "쉘·림·후프",
    "공간·마이크(G4)",
    "림샷·크로스스틱·뮤팅",
    "스틱 재질과 손",
    "3차원 공동 음향",
    "시드가 있는 휴머나이징",
];
