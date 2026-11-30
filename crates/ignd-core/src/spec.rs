//! G0 작업 명세. 모르는 필드는 조용히 무시하지 않고 거부한다(1.1절 정직한 모델).
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: &str = "0.2-g0";
pub const SAMPLE_RATE_HZ: u32 = 48_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub schema_version: String,
    pub instrument: Instrument,
    pub strike: Strike,
    pub render: RenderSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instrument {
    pub id: String,
    /// G0에서는 "membrane.single"만 받는다.
    #[serde(rename = "type")]
    pub kind: String,
    pub radius_m: f64,
    /// 단위 길이당 장력 (N/m)
    pub tension_n_per_m: f64,
    pub area_density_kg_m2: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strike {
    /// 반지름으로 나눈 타격점 [x, y]
    pub position_normalized: [f64; 2],
    pub speed_m_s: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderSettings {
    pub sample_rate_hz: u32,
    pub duration_s: f64,
}

impl Spec {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let spec: Spec = serde_json::from_str(text).map_err(|e| format!("spec 파싱 실패: {e}"))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn strike_radius_normalized(&self) -> f64 {
        let [x, y] = self.strike.position_normalized;
        crate::math::hypot(x, y)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "schema_version은 {SCHEMA_VERSION}이어야 합니다: {}",
                self.schema_version
            ));
        }
        if self.instrument.kind != "membrane.single" {
            return Err(format!(
                "미구현 악기입니다(G0은 membrane.single만): {}",
                self.instrument.kind
            ));
        }
        // 범위는 계산이 감당하는 한도이며 물성의 현실성 판정이 아니다.
        check("radius_m", self.instrument.radius_m, 0.02, 1.0)?;
        check(
            "tension_n_per_m",
            self.instrument.tension_n_per_m,
            10.0,
            1e5,
        )?;
        check(
            "area_density_kg_m2",
            self.instrument.area_density_kg_m2,
            0.01,
            10.0,
        )?;
        check("speed_m_s", self.strike.speed_m_s, 0.01, 30.0)?;
        check("duration_s", self.render.duration_s, 0.05, 30.0)?;
        if self.render.sample_rate_hz != SAMPLE_RATE_HZ {
            return Err(format!("sample_rate_hz는 {SAMPLE_RATE_HZ}만 지원합니다"));
        }
        let r = self.strike_radius_normalized();
        let limit = 1.0 - crate::contact::TIP_CONTACT_RADIUS_M / self.instrument.radius_m;
        if !(r.is_finite() && r <= limit) {
            return Err(format!(
                "타격점의 팁이 막 안에 들어오지 않습니다: r/R = {r}, 한도 {limit}"
            ));
        }
        Ok(())
    }
}

fn check(name: &str, v: f64, lo: f64, hi: f64) -> Result<(), String> {
    if v.is_finite() && v >= lo && v <= hi {
        Ok(())
    } else {
        Err(format!("{name}={v}이(가) 허용 범위 [{lo}, {hi}] 밖입니다"))
    }
}
