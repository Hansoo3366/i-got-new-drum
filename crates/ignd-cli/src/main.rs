//! `ignd` CLI.
#![forbid(unsafe_code)]

use ignd_core::analysis::diagnose;
use ignd_core::hill_climb;
use ignd_core::render::{approximations, render, SolverConfig, FULL_SCALE_PA};
use ignd_core::snare_render::{render_snare, SnareRendered};
use ignd_core::snare_spec::{self, Preset, SnareSpec};
use ignd_core::spec::{Spec, SAMPLE_RATE_HZ};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod serve;

const USAGE: &str =
    "사용법:\n  ignd render <spec.json> -o <out.wav> [--unhinged]\n  ignd diagnose <in.wav> [--channel <n>]\n  ignd compare <target.wav> <reference.wav> [--channel <n>] [--reference-channel <n>]\n  ignd hill-climb <target.json> <base.spec.json> -o <out.spec.json> [--unhinged]\n  ignd serve [--port <port>]   (127.0.0.1만, 기본 7878, 0이면 빈 포트)\n\nWAV: 16/24/32비트 정수 PCM, 32비트 float PCM. 여러 채널이면 --channel(0부터)로 고릅니다.";
const PCM24_MAX: f64 = 8_388_607.0;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["render", spec, "-o", out] => cmd_render(Path::new(spec), Path::new(out), false),
        ["render", spec, "-o", out, "--unhinged"] => {
            cmd_render(Path::new(spec), Path::new(out), true)
        }
        ["diagnose", wav, rest @ ..] => {
            options(rest, &["--channel"]).and_then(|o| cmd_diagnose(Path::new(wav), o[0]))
        }
        ["compare", a, b, rest @ ..] => options(rest, &["--channel", "--reference-channel"])
            .and_then(|o| cmd_compare(Path::new(a), Path::new(b), o[0], o[1].or(o[0]))),
        ["hill-climb", target, base, "-o", out] => {
            cmd_hill_climb(Path::new(target), Path::new(base), Path::new(out), false)
        }
        ["hill-climb", target, base, "-o", out, "--unhinged"] => {
            cmd_hill_climb(Path::new(target), Path::new(base), Path::new(out), true)
        }
        ["serve", rest @ ..] => serve_port(rest).and_then(serve::run),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_render(spec_path: &Path, out: &Path, unhinged: bool) -> Result<(), String> {
    let text =
        std::fs::read_to_string(spec_path).map_err(|e| format!("{}: {e}", spec_path.display()))?;
    match instrument_type(&text)?.as_str() {
        "membrane.snare" => render_snare_spec(&text, out, unhinged),
        _ if unhinged => Err("--unhinged는 membrane.snare에서만 지원합니다".into()),
        _ => render_single(&text, out),
    }
}

/// 악기 종류만 먼저 읽는다. 나머지는 해당 명세가 엄격하게 검사한다.
fn instrument_type(text: &str) -> Result<String, String> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("spec 파싱 실패: {e}"))?;
    v["instrument"]["type"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "spec 파싱 실패: instrument.type이 없습니다".into())
}

fn render_snare_spec(text: &str, out: &Path, unhinged: bool) -> Result<(), String> {
    let spec = SnareSpec::from_json(text, unhinged)?;
    let r = render_snare(&spec)?;
    if let Some(preset) = spec.render.preset {
        return write_preset(&spec, preset, &r, out);
    }
    write_wav(&r.pressure_pa, r.stats.peak_pressure_pa, FULL_SCALE_PA, out)?;
    let recording = match &r.recording {
        Some(rec) => Some(write_recording(&spec, rec, out)?),
        None => None,
    };
    let mut manifest = json!({
        "engine": { "name": "ignd", "version": env!("CARGO_PKG_VERSION"), "gate": "G1" },
        "environment": { "os": std::env::consts::OS, "arch": std::env::consts::ARCH },
        "spec": spec,
        "initial_state": "정지(예압이 있으면 정적 평형)",
        "seed": null,
        "output": {
            "signal": "dry: 자유 음장, 배터 헤드 중심 축상 1 m 음압(윗막 + 아랫막)",
            "sample_rate_hz": SAMPLE_RATE_HZ,
            "bits_per_sample": 24,
            "full_scale_pa": FULL_SCALE_PA,
        },
        "stats": r.stats,
        "approximations": snare_spec::approximations(&spec),
        "not_implemented": snare_spec::not_implemented(&spec),
    });
    if let (Some(rec), Some(m)) = (recording, manifest.as_object_mut()) {
        m.insert("recording".into(), rec);
    }
    write_manifest(&manifest, out)?;
    warn_switch_guard(&r);
    Ok(())
}

/// 마이크 트랙 `out.<id>.wav`와 믹스 `out.mix.wav`를 쓰고 manifest의 `recording` 항목을 돌려준다.
fn write_recording(
    spec: &SnareSpec,
    rec: &ignd_core::snare_render::Recording,
    out: &Path,
) -> Result<serde_json::Value, String> {
    use ignd_core::mic::FULL_SCALE_PA as MIC_FS;
    use ignd_core::room::FACES;
    let peak = |x: &[f64]| x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let file = |suffix: &str| out.with_extension(format!("{suffix}.wav"));
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string());
    let mics = spec.microphones.as_deref().unwrap_or(&[]);
    let mut tracks = Vec::new();
    for ((id, x), (m, d)) in rec.tracks.iter().zip(mics.iter().zip(&rec.diagnostics)) {
        let path = file(id);
        write_wav(x, peak(x), MIC_FS, &path)?;
        tracks.push(json!({
            "id": id,
            "file": name(&path),
            "pattern": m.pattern,
            "invert_polarity": m.invert_polarity,
            "position_m": m.position_m,
            "direction": m.direction,
            "peak_pa": peak(x),
            "diagnostics": d,
        }));
    }
    let mix = match (&rec.mix, &spec.mix) {
        (Some(x), Some(gains)) => {
            let path = file("mix");
            write_wav(x, peak(x), MIC_FS, &path)?;
            json!({ "file": name(&path), "gains_db": gains, "peak_pa": peak(x), "polarity": "트랙 극성 그대로 더함" })
        }
        _ => serde_json::Value::Null,
    };
    let room = &rec.room;
    let alpha: serde_json::Map<String, serde_json::Value> = FACES
        .iter()
        .zip(room.alpha)
        .map(|(f, a)| (f.to_string(), json!(a)))
        .collect();
    Ok(json!({
        "room": {
            "preset": spec.room.as_ref().and_then(|r| r.preset).map(|p| p.name()),
            "dimensions_m": room.dimensions_m,
            "absorption": alpha,
            "max_order": room.max_order,
            "air_absorption_np_per_m": room.air_absorption_np_per_m,
            "sabine_rt60_s": room.sabine_rt60_s(),
            "eyring_rt60_s": room.eyring_rt60_s(),
        },
        "sources": {
            "batter_center_m": rec.batter_center_m,
            "resonant_center_m": rec.resonant_center_m,
        },
        "signal": "마이크 트랙: 방 안의 음압(윗막·아랫막 점 음원 × ISM RIR × 마이크 지향성), Dry 아님",
        "sample_rate_hz": SAMPLE_RATE_HZ,
        "bits_per_sample": 24,
        "full_scale_pa": MIC_FS,
        "tracks": tracks,
        "mix": mix,
    }))
}

/// 클릭 Guard를 통과하지 못한 전환을 화면에 알린다(기본 경로와 프리셋이 같이 쓴다).
fn warn_switch_guard(r: &SnareRendered) {
    for g in &r.stats.switch_guard {
        if !g.passed {
            let unmeasured = || "측정 불가".to_string();
            let jump = g
                .jump_ratio
                .map_or_else(unmeasured, |v| format!("{v:.2}배"));
            let dc = g.dc_ratio.map_or_else(unmeasured, |v| format!("{v:.3}"));
            eprintln!(
                "경고: {} s의 스트레이너 전환이 클릭 Guard를 통과하지 못했습니다(점프 {jump}, DC {dc})",
                g.time_s
            );
        }
    }
}

/// 연구용 프리셋: 게이트를 통과하지 않은 구성임을 manifest와 화면에 적는다.
fn write_preset(
    spec: &SnareSpec,
    preset: Preset,
    r: &SnareRendered,
    out: &Path,
) -> Result<(), String> {
    write_wav(
        &r.pressure_pa,
        r.stats.peak_pressure_pa,
        Preset::FULL_SCALE_PA,
        out,
    )?;
    let i = &spec.instrument;
    let manifest = json!({
        "engine": { "name": "ignd", "version": env!("CARGO_PKG_VERSION"), "gate": "G1" },
        "environment": { "os": std::env::consts::OS, "arch": std::env::consts::ARCH },
        "preset": {
            "name": preset.name(),
            "status": Preset::STATUS,
            "microphones_m": preset.mics(0.5 * i.diameter_m, i.depth_m),
        },
        "spec": spec,
        "initial_state": "정지",
        "seed": null,
        "output": {
            "signal": Preset::SIGNAL,
            "sample_rate_hz": SAMPLE_RATE_HZ,
            "bits_per_sample": 24,
            "full_scale_pa": Preset::FULL_SCALE_PA,
        },
        "stats": r.stats,
        "approximations": snare_spec::preset_approximations(spec),
        "not_implemented": snare_spec::preset_not_implemented(),
    });
    write_manifest(&manifest, out)?;
    eprintln!(
        "프리셋 {}: {}. 신호는 {}",
        preset.name(),
        Preset::STATUS,
        Preset::SIGNAL
    );
    warn_switch_guard(r);
    Ok(())
}

fn write_wav(pressure: &[f64], peak: f64, full_scale: f64, out: &Path) -> Result<(), String> {
    let bytes = wav_bytes(pressure, peak, full_scale)?;
    std::fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))
}

/// 48 kHz 24비트 모노 WAV 바이트(채널 마스크는 중앙 전면). `render`와 `serve`가 같이 쓴다.
pub(crate) fn wav_bytes(pressure: &[f64], peak: f64, full_scale: f64) -> Result<Vec<u8>, String> {
    // 클리핑된 파일을 조용히 남기지 않는다.
    if peak > full_scale {
        return Err(format!(
            "음압 피크 {peak} Pa가 풀스케일 {full_scale} Pa를 넘어 WAV로 쓸 수 없습니다"
        ));
    }
    let wav_spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE_HZ,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let wav_err = |e: hound::Error| e.to_string();
    let mut bytes = Vec::new();
    let mut writer =
        hound::WavWriter::new(std::io::Cursor::new(&mut bytes), wav_spec).map_err(wav_err)?;
    for p in pressure {
        let sample = (p / full_scale * PCM24_MAX).round() as i32;
        writer.write_sample(sample).map_err(wav_err)?;
    }
    writer.finalize().map_err(wav_err)?;
    set_mono_channel_mask(&mut bytes)?;
    Ok(bytes)
}

fn write_manifest(manifest: &serde_json::Value, out: &Path) -> Result<(), String> {
    let text = serde_json::to_string_pretty(manifest).map_err(|e| e.to_string())? + "\n";
    let path = manifest_path(out);
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn render_single(text: &str, out: &Path) -> Result<(), String> {
    let spec = Spec::from_json(text)?;
    let cfg = SolverConfig::default();
    let rendered = render(&spec, &cfg)?;
    write_wav(
        &rendered.pressure_pa,
        rendered.stats.peak_pressure_pa,
        FULL_SCALE_PA,
        out,
    )?;
    let manifest = json!({
        "engine": { "name": "ignd", "version": env!("CARGO_PKG_VERSION"), "gate": "G0" },
        "environment": { "os": std::env::consts::OS, "arch": std::env::consts::ARCH },
        "spec": spec,
        "initial_state": "정지",
        "seed": null,
        "solver": cfg,
        "output": {
            "signal": "dry: 자유 음장, 배터 헤드 중심 축상 1 m 음압",
            "sample_rate_hz": SAMPLE_RATE_HZ,
            "bits_per_sample": 24,
            "full_scale_pa": FULL_SCALE_PA,
        },
        "stats": rendered.stats,
        "approximations": approximations(&cfg),
        "not_implemented": [
            "와이어·스트레이너", "하단 헤드·공기 공동", "8러그 비균일 장력",
            "쉘·후프", "연타(여러 타격)", "공간·마이크",
        ],
    });
    write_manifest(&manifest, out)
}

/// hound는 24-bit 모노의 채널 마스크를 1(왼쪽 전면)로 쓴다. 재생기가 왼쪽에만 내보낼 수
/// 있으므로 4(중앙 전면)로 바꾼다. 마스크는 WAVE_FORMAT_EXTENSIBLE 헤더의 40번째 바이트다.
fn set_mono_channel_mask(bytes: &mut [u8]) -> Result<(), String> {
    let extensible = bytes.get(20..22) == Some(&[0xFE, 0xFF]);
    match bytes.get_mut(40..44) {
        Some(mask) if extensible && *mask == [1, 0, 0, 0] => {
            mask.copy_from_slice(&[4, 0, 0, 0]);
            Ok(())
        }
        _ => Err("WAV 헤더가 예상한 형식이 아닙니다".into()),
    }
}

/// out.wav → out.manifest.json
/// 목표 지표를 향해 허용 파라미터를 결정론적으로 탐색한다(기획서 6.4). Guard 1·2·5를 어긴 후보는 기각하고
/// 직전 채택 명세로 되돌린다. 최종 명세는 `out`, 채택/기각 로그는 `out`의 `.hill-climb.json`에 쓴다.
fn cmd_hill_climb(target: &Path, base: &Path, out: &Path, unhinged: bool) -> Result<(), String> {
    let read = |p: &Path| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let t: hill_climb::Target =
        serde_json::from_str(&read(target)?).map_err(|e| format!("목표 파싱 실패: {e}"))?;
    let base_text = read(base)?;
    if instrument_type(&base_text)? != "membrane.snare" {
        return Err("hill-climb은 membrane.snare 명세만 지원합니다".into());
    }
    let r = hill_climb::hill_climb(&base_text, &t, unhinged)?;
    println!("기준 loss {:.6e} {:?}", r.initial.loss, r.initial.metrics);
    for s in &r.steps {
        let what = match (&s.verdict[..], s.guard, &s.reason) {
            ("채택", ..) => format!("채택 loss {:.6e}", s.best_loss),
            (_, Some(g), Some(why)) => format!("기각(Guard {g}: {why}), 롤백"),
            (_, None, Some(why)) => format!("기각({why}), 롤백"),
            _ => format!(
                "개선 없음 loss {:.6e} ≥ {:.6e}",
                s.loss.unwrap_or(f64::NAN),
                s.best_loss
            ),
        };
        println!(
            "#{} {} {} → {} (보폭 {}): {what}",
            s.round, s.param, s.from, s.to, s.step
        );
    }
    println!(
        "최종 loss {:.6e} {:?}, 채택 {}회, Guard 기각 {}회",
        r.last.loss, r.last.metrics, r.accepted, r.rejected_by_guard
    );
    let text = serde_json::to_string_pretty(&r.spec).map_err(|e| e.to_string())? + "\n";
    std::fs::write(out, text).map_err(|e| format!("{}: {e}", out.display()))?;
    let log = out.with_extension("hill-climb.json");
    let text = serde_json::to_string_pretty(&r).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&log, text).map_err(|e| format!("{}: {e}", log.display()))
}

fn manifest_path(wav: &Path) -> PathBuf {
    wav.with_extension("manifest.json")
}

fn serve_port(rest: &[&str]) -> Result<u16, String> {
    match rest {
        [] => Ok(serve::DEFAULT_PORT),
        ["--port", p] => p.parse().map_err(|_| format!("포트 번호가 아닙니다: {p}")),
        _ => Err(USAGE.into()),
    }
}

/// `--이름 <n>` 쌍만 받는다. 순서는 `names`를 따른다.
fn options(rest: &[&str], names: &[&str]) -> Result<Vec<Option<u16>>, String> {
    let mut out = vec![None; names.len()];
    let mut it = rest.iter();
    while let Some(flag) = it.next() {
        let slot = names
            .iter()
            .position(|n| n == flag)
            .ok_or_else(|| format!("알 수 없는 옵션 {flag}\n{USAGE}"))?;
        let value = it
            .next()
            .ok_or_else(|| format!("{flag} 뒤에 채널 번호가 없습니다"))?;
        out[slot] = Some(
            value
                .parse()
                .map_err(|_| format!("{flag}: 채널 번호가 아닙니다: {value}"))?,
        );
    }
    Ok(out)
}

/// WAV를 풀스케일 1.0의 f64로 읽는다. 정수 PCM(16/24/32비트)과 32비트 float PCM.
/// 채널이 여럿이면 `channel`(0부터)이 있어야 한다.
fn read_wav(path: &Path, channel: Option<u16>) -> Result<(Vec<f64>, u32), String> {
    let wav_err = |e: hound::Error| format!("{}: {e}", path.display());
    let mut reader = hound::WavReader::open(path).map_err(wav_err)?;
    let s = reader.spec();
    let ch = match (s.channels, channel) {
        (1, None) => 0,
        (n, Some(c)) if c < n => c,
        (n, Some(c)) => {
            return Err(format!(
                "{}: 채널 {c}가 없습니다(채널 {n}개)",
                path.display()
            ))
        }
        (n, None) => {
            return Err(format!(
                "{}: 채널이 {n}개입니다. --channel <0..{}>로 고르세요",
                path.display(),
                n - 1
            ))
        }
    };
    let (ch, step) = (usize::from(ch), usize::from(s.channels));
    let all: Vec<f64> = match (s.sample_format, s.bits_per_sample) {
        (hound::SampleFormat::Int, bits @ (16 | 24 | 32)) => {
            let scale = ((1i64 << (bits - 1)) - 1) as f64;
            reader
                .samples::<i32>()
                .map(|v| v.map(|v| f64::from(v) / scale))
                .collect::<Result<_, _>>()
                .map_err(wav_err)?
        }
        (hound::SampleFormat::Float, 32) => reader
            .samples::<f32>()
            .map(|v| v.map(f64::from))
            .collect::<Result<_, _>>()
            .map_err(wav_err)?,
        (f, b) => {
            return Err(format!(
                "{}: {b}비트 {f:?} WAV는 지원하지 않습니다(정수 16/24/32비트, float 32비트)",
                path.display()
            ))
        }
    };
    Ok((
        all.into_iter().skip(ch).step_by(step).collect(),
        s.sample_rate,
    ))
}

fn print_json<T: serde::Serialize>(v: &T) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(v).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_diagnose(path: &Path, channel: Option<u16>) -> Result<(), String> {
    let (samples, fs) = read_wav(path, channel)?;
    print_json(&diagnose(&samples, fs)?)
}

fn cmd_compare(
    target: &Path,
    reference: &Path,
    target_channel: Option<u16>,
    reference_channel: Option<u16>,
) -> Result<(), String> {
    let (a, fa) = read_wav(target, target_channel)?;
    let (b, fb) = read_wav(reference, reference_channel)?;
    print_json(&ignd_core::compare::compare(&a, fa, &b, fb)?)
}
