//! 스네어 작업 명세(G1, schema "0.2-g1"). 모르는 필드는 거부한다. 러그 하중 대신 장력을 N/m로 직접 받는다
//! (러그 하중을 장력으로 바꾸는 보정값이 아직 없다, 1.1절).
use crate::performance::{Performance, Strike, Switch};
use crate::radiation::DRY_DISTANCE_M;
use crate::snare::{Head, Params, Wire};
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: &str = "0.2-g1";
/// 한 번에 계산할 수 있는 막 노드 수와 노드·스텝의 상한(수치 방어선이며 물성 제한이 아니다)
pub const MAX_NODES: usize = 1_500_000;
pub const MAX_NODE_STEPS: f64 = 2.0e11;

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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadSpec {
    pub tension_n_per_m: f64,
    pub area_density_kg_m2: f64,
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
        Ok(())
    }

    /// 두 막의 노드 수 추정: 원 넓이 ÷ 격자 넓이(CFL 한계 격자)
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

/// manifest에 그대로 남기는 근사와 미구현 목록
pub fn approximations(spec: &SnareSpec) -> Vec<String> {
    vec![
        "방사: 각 막을 배플에 놓인 평면 음원으로 보고 Rayleigh 적분(축상 1 m). 쉘 회절, 뒷면 단락, 아랫막이 몸통에 가려지는 것을 무시".into(),
        format!("방사: 윗막({DRY_DISTANCE_M} m)과 아랫막({DRY_DISTANCE_M} m + 깊이)의 음압을 더함(기획서가 정하지 않은 해석)"),
        "공기: 균일 압력 공동(부피만 봄), 공기 부하 질량과 방사 손실을 막에 되먹이지 않음".into(),
        "막: 굽힘 강성 0, 완전 고정 경계, 작은 변위(장력 변조 없음), 균일 장력(러그별 하중 없음)".into(),
        "와이어: 1D 등가 현(굽힘·마찰 없음), 줄 간격은 아랫막 격자 한 칸에 딸려 감".into(),
        format!("와이어: 스트레이너 OFF는 와이어를 {} m 떨어뜨리고 레버는 {} s에 걸쳐 움직임(자료 없는 가정)",
            crate::performance::LEVER_DROP_M, crate::performance::LEVER_TIME_S),
        "접촉: 집중 질량 스틱과 원판 팁, 스틱 굽힘 없음, 접촉 강성 추정값".into(),
        "감쇠: 모드 감쇠 추정값. 쉘·림·스틱 몸통의 소리 없음".into(),
        match spec.render.quality {
            Quality::Draft => "샘플레이트: 내부 48 kHz, 접촉에서 생긴 고역의 에일리어싱이 남음".into(),
            Quality::Production => "샘플레이트: 내부 96 kHz를 48 kHz로 내림(20 kHz까지 평탄)".into(),
        },
        match spec.mode {
            Mode::Realistic => "범위: realistic(범위는 개발자가 정한 값이며 물성 DB가 아님)".into(),
            Mode::Unhinged => "범위: unhinged(물성·치수 제한 없음, 수치 방어선만)".into(),
        },
        "음색: 실제 녹음과 비교해 처음 5 ms의 고역이 부족함(원인 미확인, experiments/log.md)".into(),
    ]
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
