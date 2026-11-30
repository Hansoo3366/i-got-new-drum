//! 스네어 명세 → Dry 음압(48 kHz).
use crate::guard::click_guard;
use crate::performance::{perform, LEVER_TIME_S};
use crate::resample::decimate_by_two;
use crate::snare_spec::{Quality, SnareSpec};
use serde::Serialize;

/// 앞선 타격이 있는 전환의 클릭 검사
#[derive(Debug, Clone, Serialize)]
pub struct SwitchGuard {
    pub time_s: f64,
    pub passed: bool,
    pub jump_ratio: f64,
    pub dc_ratio: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnareStats {
    pub peak_pressure_pa: f64,
    pub batter_nodes: usize,
    pub resonant_nodes: usize,
    pub wire_contact_points: usize,
    pub wire_contacts: usize,
    pub peak_wire_force_n: f64,
    /// 스트레이너 레버가 와이어에 한 일
    pub lever_work_j: f64,
    pub switch_guard: Vec<SwitchGuard>,
}

#[derive(Debug, Clone)]
pub struct SnareRendered {
    pub pressure_pa: Vec<f64>,
    pub stats: SnareStats,
}

pub fn render_snare(spec: &SnareSpec) -> Result<SnareRendered, String> {
    let o = perform(&spec.params(), &spec.score())?;
    if o.diverged || o.pressure.iter().any(|v| !v.is_finite()) {
        return Err("수치 발산: 이 설정은 계산할 수 없습니다".into());
    }
    let pressure = match spec.render.quality {
        Quality::Draft => o.pressure,
        Quality::Production => decimate_by_two(&o.pressure),
    };
    let score = spec.score();
    let mut switch_guard = Vec::new();
    for s in &score.switches {
        let strike = score
            .strikes
            .iter()
            .map(|h| h.time_s)
            .filter(|t| *t <= s.time_s)
            .reduce(f64::max);
        if let Some(strike) = strike {
            let v = click_guard(&pressure, 48_000.0, strike, s.time_s, LEVER_TIME_S);
            switch_guard.push(SwitchGuard {
                time_s: s.time_s,
                passed: v.passed,
                jump_ratio: v.jump_ratio,
                dc_ratio: v.dc_ratio,
            });
        }
    }
    let peak = pressure.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    Ok(SnareRendered {
        stats: SnareStats {
            peak_pressure_pa: peak,
            batter_nodes: o.batter_nodes,
            resonant_nodes: o.resonant_nodes,
            wire_contact_points: o.contact_points,
            wire_contacts: o.wire_contacts,
            peak_wire_force_n: o.peak_wire_force,
            lever_work_j: o.lever_work_j,
            switch_guard,
        },
        pressure_pa: pressure,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(quality: &str) -> SnareSpec {
        let text = include_str!("../../../tests/golden/snare_off.spec.json")
            .replace("\"draft\"", &format!("\"{quality}\""))
            .replace("\"duration_s\": 0.4", "\"duration_s\": 0.1");
        SnareSpec::from_json(&text, false).unwrap()
    }

    /// production은 내부 96 kHz를 48 kHz로 내린 것이라 길이가 같고, 20 ms 뒤의 타격 시각도 같다.
    #[test]
    fn production_is_decimated_to_the_same_timeline_as_draft() {
        let draft = render_snare(&spec("draft")).unwrap().pressure_pa;
        let production = render_snare(&spec("production")).unwrap().pressure_pa;
        assert_eq!(draft.len(), 4800);
        assert_eq!(production.len(), 4800);
        let onset = |x: &[f64]| {
            let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            x.iter().position(|v| v.abs() > 0.02 * peak).unwrap() as f64
        };
        assert!((onset(&draft) - onset(&production)).abs() <= 3.0);
    }
}
