//! `ignd` CLI.
#![forbid(unsafe_code)]

use ignd_core::analysis::diagnose;
use ignd_core::render::{approximations, render, SolverConfig, FULL_SCALE_PA};
use ignd_core::spec::{Spec, SAMPLE_RATE_HZ};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "사용법:\n  ignd render <spec.json> -o <out.wav>\n  ignd diagnose <in.wav>";
const PCM24_MAX: f64 = 8_388_607.0;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["render", spec, "-o", out] => cmd_render(Path::new(spec), Path::new(out)),
        ["diagnose", wav] => cmd_diagnose(Path::new(wav)),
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

fn cmd_render(spec_path: &Path, out: &Path) -> Result<(), String> {
    let text =
        std::fs::read_to_string(spec_path).map_err(|e| format!("{}: {e}", spec_path.display()))?;
    let spec = Spec::from_json(&text)?;
    let cfg = SolverConfig::default();
    let rendered = render(&spec, &cfg)?;

    // 클리핑된 파일을 조용히 남기지 않는다.
    if rendered.stats.peak_pressure_pa > FULL_SCALE_PA {
        return Err(format!(
            "음압 피크 {} Pa가 풀스케일 {FULL_SCALE_PA} Pa를 넘어 WAV로 쓸 수 없습니다",
            rendered.stats.peak_pressure_pa
        ));
    }

    let wav_spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE_HZ,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let wav_err = |e: hound::Error| format!("{}: {e}", out.display());
    let mut bytes = Vec::new();
    let mut writer =
        hound::WavWriter::new(std::io::Cursor::new(&mut bytes), wav_spec).map_err(wav_err)?;
    for p in &rendered.pressure_pa {
        let sample = (p / FULL_SCALE_PA * PCM24_MAX).round() as i32;
        writer.write_sample(sample).map_err(wav_err)?;
    }
    writer.finalize().map_err(wav_err)?;
    set_mono_channel_mask(&mut bytes)?;
    std::fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;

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
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n";
    let path = manifest_path(out);
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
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
fn manifest_path(wav: &Path) -> PathBuf {
    wav.with_extension("manifest.json")
}

fn cmd_diagnose(path: &Path) -> Result<(), String> {
    let wav_err = |e: hound::Error| format!("{}: {e}", path.display());
    let mut reader = hound::WavReader::open(path).map_err(wav_err)?;
    let s = reader.spec();
    if s.channels != 1 || s.sample_format != hound::SampleFormat::Int {
        return Err("모노 정수 PCM WAV만 지원합니다".into());
    }
    let scale = ((1i64 << (s.bits_per_sample - 1)) - 1) as f64;
    let samples = reader
        .samples::<i32>()
        .map(|v| v.map(|v| f64::from(v) / scale))
        .collect::<Result<Vec<_>, _>>()
        .map_err(wav_err)?;
    let d = diagnose(&samples, s.sample_rate)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&d).map_err(|e| e.to_string())?
    );
    Ok(())
}
