//! Hill-climb(기획서 6.4, 11.1): 목표 지표를 향해 허용 파라미터를 결정론적으로 깎고, Guard를 어긴 후보는
//! 자동으로 기각해 직전 채택 명세로 되돌린다.
//!
//! - Decider(loss): Σ w·((m − t)/s)². m은 렌더 신호(WAV와 같은 풀스케일 단위, 양자화 전)의 `diagnose` 지표다.
//! - 탐색: 좌표 패턴 탐색. 회차마다 파라미터를 정한 순서로 돌며 값 × (1 + step), × (1 − step)을 시도하고,
//!   loss가 줄면서 Guard를 통과하면 채택한다. 한 회차에 채택이 없으면 step을 반으로 줄인다. 난수는 없다.
//! - Guard 1(수치 안정성): 렌더 오류(발산), NaN/Inf, 피크가 풀스케일을 넘음(클리핑).
//! - Guard 2(아티팩트): 스트레이너 전환의 클릭 Guard 실패, 렌더 끝 20 ms 평균 ÷ 피크 ≥ 0.01(DC 잔류).
//! - Guard 5(물리 범위): realistic 명세 검사 실패. unhinged에서는 범위 검사가 없다.
//! - Guard 3(검증셋)·4(속도)는 자동 탐색에 넣지 않는다(`AGENTS.md`의 수동 절차).
use crate::analysis::diagnose;
use crate::render::FULL_SCALE_PA;
use crate::snare_render::{render_snare, SnareRendered};
use crate::snare_spec::{Preset, SnareSpec};
use crate::spec::SAMPLE_RATE_HZ;
use crate::tension::lug_mean;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// 지표 하나의 목표
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MetricTarget {
    pub target: f64,
    /// 오차의 척도(기본 |target|)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    #[serde(default = "one")]
    pub weight: f64,
}

fn one() -> f64 {
    1.0
}
fn default_step() -> f64 {
    0.1
}
fn default_min_step() -> f64 {
    0.01
}
fn default_rounds() -> usize {
    20
}

/// 목표 지표 JSON
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    /// `diagnose` 지표 이름 → 목표
    pub metrics: BTreeMap<String, MetricTarget>,
    /// 탐색할 파라미터(명세 경로, `ALLOWED` 안). 이 순서로 돈다.
    pub params: Vec<String>,
    /// 첫 상대 보폭
    #[serde(default = "default_step")]
    pub step: f64,
    /// 보폭이 이보다 작아지면 멈춘다
    #[serde(default = "default_min_step")]
    pub min_step: f64,
    /// 최대 회차
    #[serde(default = "default_rounds")]
    pub max_rounds: usize,
}

/// 탐색할 수 있는 파라미터. 형상·연주·렌더·mode·프리셋은 음색을 "맞추는" 대신 측정 조건을 바꾸므로 뺀다.
pub const ALLOWED: &[&str] = &[
    "instrument.batter.tension_n_per_m",
    "instrument.resonant.tension_n_per_m",
    "instrument.batter.lug_tensions_n_per_m[0..7]",
    "instrument.resonant.lug_tensions_n_per_m[0..7]",
    "instrument.batter.area_density_kg_m2",
    "instrument.resonant.area_density_kg_m2",
    "instrument.strainer.wire_tension_n",
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Param {
    Tension(&'static str),
    Lug(&'static str, usize),
    Density(&'static str),
    WireTension,
}

fn parse_param(s: &str) -> Result<Param, String> {
    for head in ["batter", "resonant"] {
        let prefix = format!("instrument.{head}.");
        if let Some(rest) = s.strip_prefix(&prefix) {
            if rest == "tension_n_per_m" {
                return Ok(Param::Tension(head));
            }
            if rest == "area_density_kg_m2" {
                return Ok(Param::Density(head));
            }
            if let Some(i) = rest
                .strip_prefix("lug_tensions_n_per_m[")
                .and_then(|r| r.strip_suffix(']'))
                .and_then(|i| i.parse::<usize>().ok())
                .filter(|i| *i < 8)
            {
                return Ok(Param::Lug(head, i));
            }
        }
    }
    if s == "instrument.strainer.wire_tension_n" {
        return Ok(Param::WireTension);
    }
    Err(format!(
        "탐색할 수 없는 파라미터입니다: {s} (허용: {})",
        ALLOWED.join(", ")
    ))
}

fn lugs_of(v: &Value, head: &str) -> Option<[f64; 8]> {
    let a = v["instrument"][head]["lug_tensions_n_per_m"].as_array()?;
    let mut l = [0.0; 8];
    for (i, x) in a.iter().enumerate().take(8) {
        l[i] = x.as_f64()?;
    }
    (a.len() == 8).then_some(l)
}

fn get(v: &Value, p: Param) -> Result<f64, String> {
    let x = match p {
        Param::Tension(h) => v["instrument"][h]["tension_n_per_m"].as_f64(),
        Param::Lug(h, i) => lugs_of(v, h).map(|l| l[i]),
        Param::Density(h) => v["instrument"][h]["area_density_kg_m2"].as_f64(),
        Param::WireTension => v["instrument"]["strainer"]["wire_tension_n"].as_f64(),
    };
    x.ok_or_else(|| format!("기준 명세에 {p:?} 값이 없습니다"))
}

/// 파라미터를 바꾼다. 러그가 있는 막의 장력은 8러그를 같은 비로, 러그 하나를 바꾸면 장력을 평균으로 맞춘다.
fn set(v: &mut Value, p: Param, x: f64) -> Result<(), String> {
    match p {
        Param::Tension(h) => {
            if let Some(l) = lugs_of(v, h) {
                let ratio = x / v["instrument"][h]["tension_n_per_m"].as_f64().unwrap_or(x);
                let l = l.map(|t| t * ratio);
                v["instrument"][h]["lug_tensions_n_per_m"] = serde_json::json!(l);
                v["instrument"][h]["tension_n_per_m"] = lug_mean(&l).into();
            } else {
                v["instrument"][h]["tension_n_per_m"] = x.into();
            }
        }
        Param::Lug(h, i) => {
            let mut l = lugs_of(v, h).ok_or("러그가 없는 막의 러그는 바꿀 수 없습니다")?;
            l[i] = x;
            v["instrument"][h]["lug_tensions_n_per_m"] = serde_json::json!(l);
            v["instrument"][h]["tension_n_per_m"] = lug_mean(&l).into();
        }
        Param::Density(h) => v["instrument"][h]["area_density_kg_m2"] = x.into(),
        Param::WireTension => v["instrument"]["strainer"]["wire_tension_n"] = x.into(),
    }
    Ok(())
}

/// 후보를 기각한 Guard
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rejection {
    pub guard: u8,
    pub reason: String,
}

/// 기준 명세나 후보의 평가 결과
#[derive(Debug, Clone, Serialize)]
pub struct Scored {
    pub loss: f64,
    pub metrics: BTreeMap<String, f64>,
}

/// 로그 한 줄
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub round: usize,
    pub param: String,
    pub from: f64,
    pub to: f64,
    pub step: f64,
    /// "채택", "개선 없음", "기각"
    pub verdict: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guard: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loss: Option<f64>,
    /// 이 줄 뒤의 채택 loss
    pub best_loss: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub target: Target,
    pub initial: Scored,
    #[serde(rename = "final")]
    pub last: Scored,
    pub steps: Vec<Step>,
    pub accepted: usize,
    pub rejected_by_guard: usize,
    /// 최종 파라미터 값(탐색 순서)
    pub params: Vec<(String, f64)>,
    pub spec: SnareSpec,
}

/// 렌더 신호를 Guard 1·2로 검사하고 풀스케일 단위로 바꾼다.
fn guard_signal(
    spec: &SnareSpec,
    rendered: Result<SnareRendered, String>,
) -> Result<Vec<f64>, Rejection> {
    let reject = |guard: u8, reason: String| Rejection { guard, reason };
    let r = rendered.map_err(|e| reject(1, format!("렌더 실패: {e}")))?;
    if r.pressure_pa.iter().any(|v| !v.is_finite()) {
        return Err(reject(1, "NaN/Inf".into()));
    }
    let full_scale = if spec.render.preset.is_some() {
        Preset::FULL_SCALE_PA
    } else {
        FULL_SCALE_PA
    };
    let peak = r.pressure_pa.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if peak > full_scale {
        return Err(reject(
            1,
            format!("클리핑: 피크 {peak} Pa > 풀스케일 {full_scale} Pa"),
        ));
    }
    if peak == 0.0 {
        return Err(reject(1, "무음".into()));
    }
    if let Some(g) = r.stats.switch_guard.iter().find(|g| !g.passed) {
        return Err(reject(
            2,
            format!(
                "{} s 스트레이너 전환 클릭(점프 {:?}, DC {:?})",
                g.time_s, g.jump_ratio, g.dc_ratio
            ),
        ));
    }
    let tail = (0.02 * SAMPLE_RATE_HZ as f64) as usize;
    let x = &r.pressure_pa;
    let tail = &x[x.len().saturating_sub(tail)..];
    let mut s = 0.0;
    for v in tail {
        s += v;
    }
    let dc = (s / tail.len() as f64).abs() / peak;
    if dc >= 0.01 {
        return Err(reject(2, format!("DC 잔류: 끝 20 ms 평균 ÷ 피크 = {dc}")));
    }
    Ok(x.iter().map(|v| v / full_scale).collect())
}

fn score(x: &[f64], target: &Target) -> Result<Scored, String> {
    let d = diagnose(x, SAMPLE_RATE_HZ)?;
    let d = serde_json::to_value(d).map_err(|e| e.to_string())?;
    let mut metrics = BTreeMap::new();
    let mut loss = 0.0;
    for (name, t) in &target.metrics {
        let m = d
            .get(name)
            .ok_or_else(|| format!("알 수 없는 지표입니다: {name}"))?
            .as_f64()
            .ok_or_else(|| format!("지표 {name}를 잴 수 없습니다"))?;
        let s = t.scale.unwrap_or(t.target.abs());
        let e = (m - t.target) / s;
        loss += t.weight * e * e;
        metrics.insert(name.clone(), m);
    }
    Ok(Scored { loss, metrics })
}

/// 명세 JSON을 검사(Guard 5)·렌더·Guard 1·2·지표까지 평가한다. Ok(Err)는 지표를 잴 수 없음.
fn evaluate(
    v: &Value,
    target: &Target,
    unhinged: bool,
    render: &mut dyn FnMut(&SnareSpec) -> Result<SnareRendered, String>,
) -> Result<(SnareSpec, Result<Scored, String>), Rejection> {
    let spec = SnareSpec::from_json(&v.to_string(), unhinged).map_err(|e| Rejection {
        guard: 5,
        reason: e,
    })?;
    let x = guard_signal(&spec, render(&spec))?;
    let scored = score(&x, target);
    Ok((spec, scored))
}

fn check_target(target: &Target) -> Result<Vec<Param>, String> {
    if target.metrics.is_empty() || target.params.is_empty() {
        return Err("metrics와 params는 비울 수 없습니다".into());
    }
    for (name, t) in &target.metrics {
        let s = t.scale.unwrap_or(t.target.abs());
        if !(t.target.is_finite()
            && s.is_finite()
            && s > 0.0
            && t.weight.is_finite()
            && t.weight > 0.0)
        {
            return Err(format!(
                "지표 {name}: target은 유한하고 scale(기본 |target|)과 weight는 양수여야 합니다"
            ));
        }
    }
    if !(target.step > 0.0
        && target.step < 1.0
        && target.min_step > 0.0
        && target.min_step <= target.step)
    {
        return Err("0 < min_step ≤ step < 1이어야 합니다".into());
    }
    let params: Vec<Param> = target
        .params
        .iter()
        .map(|s| parse_param(s))
        .collect::<Result<_, _>>()?;
    if (1..params.len()).any(|i| params[..i].contains(&params[i])) {
        return Err("params에 같은 파라미터가 두 번 있습니다".into());
    }
    Ok(params)
}

/// 실제 렌더로 hill-climb을 돈다.
pub fn hill_climb(base_json: &str, target: &Target, unhinged: bool) -> Result<Report, String> {
    hill_climb_with(base_json, target, unhinged, &mut render_snare)
}

/// 렌더 함수를 주입한 hill-climb(시험용). `log`는 줄마다 불린다.
pub fn hill_climb_with(
    base_json: &str,
    target: &Target,
    unhinged: bool,
    render: &mut dyn FnMut(&SnareSpec) -> Result<SnareRendered, String>,
) -> Result<Report, String> {
    let params = check_target(target)?;
    let mut cur: Value =
        serde_json::from_str(base_json).map_err(|e| format!("spec 파싱 실패: {e}"))?;
    for p in &params {
        get(&cur, *p)?;
    }
    let (mut spec, initial) = match evaluate(&cur, target, unhinged, render) {
        Ok((spec, scored)) => (spec, scored?),
        Err(r) => {
            return Err(format!(
                "기준 명세가 Guard {}를 통과하지 못합니다: {}",
                r.guard, r.reason
            ))
        }
    };
    let mut best = initial.clone();
    let mut steps = Vec::new();
    let mut step = target.step;
    for round in 1..=target.max_rounds {
        if step < target.min_step || best.loss == 0.0 {
            break;
        }
        let mut moved = false;
        for (p, name) in params.iter().zip(&target.params) {
            for sign in [1.0, -1.0] {
                let from = get(&cur, *p)?;
                let to = from * (1.0 + sign * step);
                let mut cand = cur.clone();
                set(&mut cand, *p, to)?;
                let mut line = Step {
                    round,
                    param: name.clone(),
                    from,
                    to,
                    step,
                    verdict: "기각".into(),
                    guard: None,
                    reason: None,
                    loss: None,
                    best_loss: best.loss,
                };
                let accepted = match evaluate(&cand, target, unhinged, render) {
                    Err(r) => {
                        line.guard = Some(r.guard);
                        line.reason = Some(r.reason);
                        false
                    }
                    Ok((_, Err(e))) => {
                        line.reason = Some(e);
                        false
                    }
                    Ok((s, Ok(scored))) => {
                        line.loss = Some(scored.loss);
                        if scored.loss < best.loss {
                            line.verdict = "채택".into();
                            line.best_loss = scored.loss;
                            best = scored;
                            spec = s;
                            cur = cand;
                            true
                        } else {
                            line.verdict = "개선 없음".into();
                            false
                        }
                    }
                };
                steps.push(line);
                if accepted {
                    moved = true;
                    break;
                }
            }
        }
        if !moved {
            step *= 0.5;
        }
    }
    let accepted = steps.iter().filter(|s| s.verdict == "채택").count();
    let rejected_by_guard = steps.iter().filter(|s| s.guard.is_some()).count();
    let values = params
        .iter()
        .zip(&target.params)
        .map(|(p, n)| Ok((n.clone(), get(&cur, *p)?)))
        .collect::<Result<_, String>>()?;
    Ok(Report {
        target: target.clone(),
        initial,
        last: best,
        steps,
        accepted,
        rejected_by_guard,
        params: values,
        spec,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{exp, sin, PI};
    use crate::snare_render::{SnareStats, SwitchGuard};

    const BASE: &str = include_str!("../../../tests/golden/snare_off.spec.json");

    /// 윗막 장력에 따라 진동수가 √T로 오르는 가짜 렌더. `fault`가 그 장력에서 낼 결함을 정한다.
    fn fake(
        fault: impl Fn(f64) -> Option<&'static str>,
    ) -> impl FnMut(&SnareSpec) -> Result<SnareRendered, String> {
        move |s: &SnareSpec| {
            let t = s.instrument.batter.tension_n_per_m;
            let f = 200.0 * crate::math::sqrt(t / 3000.0);
            let mut x: Vec<f64> = (0..14_400)
                .map(|i| {
                    let u = i as f64 / 48_000.0;
                    exp(-20.0 * u) * sin(2.0 * PI * f * u)
                })
                .collect();
            let mut switch_guard = Vec::new();
            match fault(t) {
                Some("diverge") => return Err("수치 발산".into()),
                Some("nan") => x[100] = f64::NAN,
                Some("clip") => x[100] = 1e6,
                Some("dc") => x.iter_mut().for_each(|v| *v += 0.05),
                Some("click") => switch_guard.push(SwitchGuard {
                    time_s: 0.1,
                    passed: false,
                    jump_ratio: Some(3.0),
                    dc_ratio: Some(0.0),
                }),
                _ => {}
            }
            Ok(SnareRendered {
                pressure_pa: x,
                stats: SnareStats {
                    peak_pressure_pa: 0.0,
                    batter_nodes: 0,
                    resonant_nodes: 0,
                    wire_contact_points: 0,
                    wire_contacts: 0,
                    peak_wire_force_n: 0.0,
                    lever_work_j: 0.0,
                    switch_guard,
                },
                recording: None,
            })
        }
    }

    fn target(f01: f64) -> Target {
        serde_json::from_value(serde_json::json!({
            "metrics": {"f01_hz": {"target": f01}},
            "params": ["instrument.batter.tension_n_per_m"],
        }))
        .unwrap()
    }

    /// 시험 4: 3300 N/m 후보에서 결함을 내면 그 Guard로 기각되고, 현재 명세는 3000에 남은 채 다른 방향으로 간다.
    #[test]
    fn guard_violations_are_rejected_and_rolled_back() {
        let f_up = 200.0 * crate::math::sqrt(3600.0 / 3000.0);
        for (fault, guard) in [
            ("diverge", 1),
            ("nan", 1),
            ("clip", 1),
            ("click", 2),
            ("dc", 2),
        ] {
            let bad = |t: f64| (t > 3200.0).then_some(fault);
            let r = hill_climb_with(BASE, &target(f_up), false, &mut fake(bad)).unwrap();
            let first = &r.steps[0];
            assert_eq!(first.verdict, "기각", "{fault}");
            assert_eq!(first.guard, Some(guard), "{fault}: {first:?}");
            assert!((first.to - 3300.0).abs() < 1e-9);
            // 롤백: 3200을 넘는 값은 한 번도 채택되지 않았다
            assert!(r.params[0].1 <= 3200.0, "{fault}: {:?}", r.params);
            assert!(r
                .steps
                .iter()
                .filter(|s| s.verdict == "채택")
                .all(|s| s.to <= 3200.0));
            assert!(r.rejected_by_guard >= 1);
        }
    }

    /// 시험 1의 단위판(가짜 렌더): 목표 쪽으로 수렴하고 채택 loss는 단조 감소한다.
    #[test]
    fn climbs_toward_the_target() {
        let r = hill_climb_with(BASE, &target(214.0), false, &mut fake(|_| None)).unwrap();
        assert!(
            r.last.loss < 0.05 * r.initial.loss,
            "{} {}",
            r.last.loss,
            r.initial.loss
        );
        let mut prev = r.initial.loss;
        for s in r.steps.iter().filter(|s| s.verdict == "채택") {
            assert!(s.best_loss < prev);
            prev = s.best_loss;
        }
    }

    /// 시험 5: 화이트리스트 밖, 알 수 없는 지표, Guard를 통과하지 못하는 기준 명세는 오류다.
    #[test]
    fn bad_targets_and_bases_are_errors() {
        let mut t = target(214.0);
        t.params = vec!["render.duration_s".into()];
        let e = hill_climb_with(BASE, &t, false, &mut fake(|_| None)).unwrap_err();
        assert!(e.contains("탐색할 수 없는"), "{e}");
        t.params = vec!["instrument.batter.lug_tensions_n_per_m[2]".into()];
        assert!(hill_climb_with(BASE, &t, false, &mut fake(|_| None)).is_err());
        let mut t = target(214.0);
        t.metrics.insert(
            "loudness".into(),
            MetricTarget {
                target: 1.0,
                scale: None,
                weight: 1.0,
            },
        );
        let e = hill_climb_with(BASE, &t, false, &mut fake(|_| None)).unwrap_err();
        assert!(e.contains("알 수 없는 지표"), "{e}");
        let e =
            hill_climb_with(BASE, &target(214.0), false, &mut fake(|_| Some("nan"))).unwrap_err();
        assert!(e.contains("Guard 1"), "{e}");
    }

    /// 러그가 있는 막: 장력은 8러그를 같은 비로, 러그 하나는 평균을 다시 맞춘다(명세 검사를 통과한다).
    #[test]
    fn lug_parameters_keep_the_mean_consistent() {
        let mut v: Value = serde_json::from_str(BASE).unwrap();
        v["instrument"]["batter"]["lug_tensions_n_per_m"] =
            serde_json::json!([2800.0, 3400.0, 4200.0, 3600.0, 3000.0, 2900.0, 3100.0, 3000.0]);
        v["instrument"]["batter"]["tension_n_per_m"] = 3250.0.into();
        let t = Param::Tension("batter");
        set(&mut v, t, 3575.0).unwrap();
        assert!(SnareSpec::from_json(&v.to_string(), false).is_ok());
        assert!((get(&v, Param::Lug("batter", 2)).unwrap() - 4620.0).abs() < 1e-9);
        set(&mut v, Param::Lug("batter", 0), 5000.0).unwrap();
        assert!(SnareSpec::from_json(&v.to_string(), false).is_ok());
        assert!(parse_param("instrument.batter.lug_tensions_n_per_m[8]").is_err());
    }
}
