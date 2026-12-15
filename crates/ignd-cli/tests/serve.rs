//! `ignd serve` 종단 시험: 127.0.0.1:0에 실제 서버를 띄우고 표준 라이브러리 TCP로 요청한다.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Server {
    child: Child,
    port: u16,
}

impl Server {
    fn start() -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ignd"))
            .args(["serve", "--port", "0"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let port = line
            .split("127.0.0.1:")
            .nth(1)
            .and_then(|s| s.split('/').next())
            .and_then(|p| p.parse().ok())
            .unwrap_or_else(|| panic!("포트를 못 읽음: {line}"));
        Server { child, port }
    }

    /// (상태, 본문)
    fn request(&self, method: &str, path: &str, headers: &[&str], body: &str) -> (u16, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
        let mut req = format!("{method} {path} HTTP/1.1\r\n");
        if !headers.iter().any(|h| h.starts_with("Host:")) {
            req += &format!("Host: 127.0.0.1:{}\r\n", self.port);
        }
        for h in headers {
            req += &format!("{h}\r\n");
        }
        req += &format!("Content-Length: {}\r\n\r\n{body}", body.len());
        s.write_all(req.as_bytes()).unwrap();
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).unwrap();
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&raw[..split]).to_string();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, raw[split + 4..].to_vec())
    }

    fn post_json(&self, path: &str, body: &str) -> (u16, serde_json::Value) {
        let (status, b) = self.request("POST", path, &["Content-Type: application/json"], body);
        (status, serde_json::from_slice(&b).unwrap())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn unbase64(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => panic!("base64 아님"),
    };
    let mut out = Vec::new();
    for chunk in s.as_bytes().chunks(4) {
        let pad = chunk.iter().filter(|&&c| c == b'=').count();
        let n = chunk
            .iter()
            .map(|&c| if c == b'=' { 0 } else { u32::from(val(c)) })
            .fold(0u32, |a, v| (a << 6) | v);
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..3 - pad]);
    }
    out
}

#[test]
fn serve_static_files_and_guards() {
    let srv = Server::start();
    let (st, body) = srv.request("GET", "/", &[], "");
    assert_eq!(st, 200);
    let html = String::from_utf8(body).unwrap();
    assert!(html.contains("<canvas id=\"pad\"") && html.contains("연구용 프리셋 전용"));
    assert_eq!(srv.request("GET", "/app.js", &[], "").0, 200);
    assert_eq!(srv.request("GET", "/style.css", &[], "").0, 200);
    assert_eq!(srv.request("GET", "/nope", &[], "").0, 404);
    assert_eq!(srv.request("GET", "/api/render", &[], "").0, 405);
    // 다른 Host(DNS 리바인딩)와 JSON이 아닌 POST는 거절
    assert_eq!(srv.request("GET", "/", &["Host: evil.example"], "").0, 403);
    let (st, _) = srv.request("POST", "/api/render", &["Content-Type: text/plain"], "{}");
    assert_eq!(st, 415);
    let (st, _) = srv.request("GET", "/", &[&format!("Host: localhost:{}", srv.port)], "");
    assert_eq!(st, 200);
}

#[test]
fn serve_renders_the_default_spec_like_the_cli() {
    let srv = Server::start();
    let (st, body) = srv.request("GET", "/api/default", &[], "");
    assert_eq!(st, 200);
    // 기본 명세는 연구용 프리셋의 예제 그대로다(등록 S2)
    let example =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/snare_research_close_mic.json");
    assert!(std::fs::read(example).unwrap() == body);
    let mut parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed["instrument"]["type"], "membrane.snare");
    assert_eq!(parsed["render"]["preset"], "research_close_mic");
    assert_eq!(parsed["render"]["quality"], "production");
    assert!(parsed["room"].is_null() && parsed["microphones"].is_null());
    // 시험 시간을 줄이려고 길이만 줄인다(프리셋 production 그대로). 0.1 s면 진단 값 일부가 비어 0.2 s로 둔다.
    parsed["render"]["duration_s"] = 0.2.into();
    let spec = parsed.to_string();
    let (st, r) = srv.post_json("/api/render", &spec);
    assert_eq!(st, 200, "{r}");
    let wav = unbase64(r["wav_base64"].as_str().unwrap());
    assert_eq!((&wav[..4], &wav[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
    let d = &r["diagnosis"];
    for k in [
        "f01_hz",
        "spectral_centroid_hz",
        "crest_factor",
        "hf_drop_db",
        "envelope_roughness",
    ] {
        assert!(d[k].as_f64().is_some(), "{k}: {d}");
    }
    assert!(r["stats"]["wire_contacts"].as_u64().unwrap() > 0);
    assert!(!r["approximations"].as_array().unwrap().is_empty());
    // CLI `ignd render`와 바이트까지 같다
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let (spec_path, out) = (
        dir.join("serve_default.json"),
        dir.join("serve_default.wav"),
    );
    std::fs::write(&spec_path, &spec).unwrap();
    let cli = Command::new(env!("CARGO_BIN_EXE_ignd"))
        .args([
            "render",
            spec_path.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(cli.status.success());
    assert!(
        std::fs::read(&out).unwrap() == wav,
        "serve와 CLI의 WAV가 다릅니다"
    );
    // {spec, unhinged} 형식도 받는다
    let wrapped = format!("{{\"spec\": {spec}, \"unhinged\": false}}");
    assert_eq!(srv.post_json("/api/render", &wrapped).0, 200);
}

#[test]
fn serve_rejects_bad_input_with_400_json() {
    let srv = Server::start();
    let (st, r) = srv.post_json("/api/render", "{bad");
    assert_eq!(st, 400);
    assert!(r["error"].as_str().unwrap().contains("JSON"));
    let mut spec: serde_json::Value = serde_json::from_str(studio_draft_spec()).unwrap();
    spec["instrument"]["batter"]["tension_n_per_m"] = 1e6.into();
    let (st, r) = srv.post_json("/api/render", &spec.to_string());
    assert_eq!(st, 400);
    assert!(r["error"].as_str().unwrap().contains("tension"), "{r}");
    // 프리뷰 캐시도 같은 검증으로 400
    let (st, r) = srv.post_json("/api/preview-cache", &spec.to_string());
    assert_eq!(st, 400, "{r}");
    // 프리셋은 방·마이크와 함께 쓸 수 없다(이 명세에는 방이 있다): 프리뷰도 같은 검증으로 400
    spec["render"]["preset"] = "research_close_mic".into();
    spec["render"]["quality"] = "production".into();
    spec["instrument"]["batter"]["tension_n_per_m"] = 3000.0.into();
    let (st, r) = srv.post_json("/api/preview-cache", &spec.to_string());
    assert_eq!(st, 400);
    assert!(r["error"].as_str().unwrap().contains("프리셋"), "{r}");
}

/// 프리셋 미리듣기(experiments/log.md "연구용 프리셋의 연주용 미리듣기 캐시" C4, C6):
/// 프리셋 미리듣기 A를 보내고 2 s 뒤 같은 요청 B를 보내면 A는 409이고 B를 보낸 뒤 1 s 안에 온다.
/// B는 production 여섯 타와 프리셋 안내를 돌려준다.
#[test]
fn serve_preset_preview_is_production_and_cancellable() {
    let srv = Server::start();
    let mut spec: serde_json::Value = serde_json::from_str(ignd_cli_default_spec()).unwrap();
    spec["render"]["preset"] = "research_close_mic".into();
    spec["render"]["quality"] = "production".into();
    let spec = spec.to_string();
    let (a, b) = std::thread::scope(|s| {
        let srv = &srv;
        let spec = &spec;
        let a = s.spawn(move || {
            let r = srv.post_json("/api/preview-cache", spec);
            (r.0, std::time::Instant::now())
        });
        std::thread::sleep(Duration::from_secs(2));
        let sent = std::time::Instant::now();
        let b = s.spawn(move || {
            let r = srv.post_json("/api/preview-cache", spec);
            (r, sent.elapsed())
        });
        let (a_status, a_done) = a.join().unwrap();
        let (b_r, b_time) = b.join().unwrap();
        ((a_status, a_done.duration_since(sent)), (b_r, b_time))
    });
    let ((b_status, r), b_time) = b;
    println!(
        "프리셋 미리듣기 C4: A {} 응답까지 {:.0} ms, B {} 응답까지 {:.1} s(서버 elapsed {:.1} s)",
        a.0,
        a.1.as_secs_f64() * 1e3,
        b_status,
        b_time.as_secs_f64(),
        r["elapsed_ms"].as_f64().unwrap_or(f64::NAN) / 1e3
    );
    assert_eq!((a.0, b_status), (409, 200), "{r}");
    assert!(a.1 <= Duration::from_secs(1), "{:?}", a.1);
    assert_eq!(r["quality"], "production");
    assert_eq!(r["preset"]["name"], "research_close_mic");
    let notice = r["notice"].as_str().unwrap();
    for want in [
        "연구용 프리셋",
        "게이트 미통과",
        "가상 근접 마이크 믹스(Dry 아님)",
        "연타의 물리가 아닙니다",
    ] {
        assert!(notice.contains(want), "{notice}");
    }
    let hits = r["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 6);
    for h in hits {
        assert!(h["error"].is_null(), "{h}");
        assert_eq!(&unbase64(h["wav_base64"].as_str().unwrap())[..4], b"RIFF");
    }
}

/// 프리뷰 캐시: 중앙/가장자리 × 약/중/강 여섯 타가 오고, 병렬로 계산해도 단타 렌더와 바이트가 같다.
#[test]
fn serve_preview_cache_returns_six_deterministic_hits() {
    let srv = Server::start();
    let spec = studio_draft_spec().to_string();
    let (st, r) = srv.post_json("/api/preview-cache", &spec);
    assert_eq!(st, 200, "{r}");
    let hits = r["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 6);
    let elapsed = r["elapsed_ms"].as_f64().unwrap();
    println!("프리뷰 캐시 6타: {elapsed:.0} ms, 스레드 {}", r["workers"]);
    assert!(elapsed > 0.0 && r["notice"].as_str().unwrap().contains("draft"));
    let mut seen = Vec::new();
    for h in hits {
        assert!(h["error"].is_null(), "{h}");
        let wav = unbase64(h["wav_base64"].as_str().unwrap());
        assert_eq!(&wav[..4], b"RIFF");
        seen.push(format!(
            "{}/{}",
            h["position"].as_str().unwrap(),
            h["strength"].as_str().unwrap()
        ));
    }
    for want in [
        "center/soft",
        "center/mid",
        "center/hard",
        "edge/soft",
        "edge/mid",
        "edge/hard",
    ] {
        assert!(seen.iter().any(|s| s == want), "{want}");
    }
    // 가장자리·강타 하나를 단타 렌더와 비교(작업 단위 병렬이 결정론을 깨지 않음)
    let edge_hard = hits
        .iter()
        .find(|h| h["position"] == "edge" && h["strength"] == "hard")
        .unwrap();
    let mut single: serde_json::Value = serde_json::from_str(&spec).unwrap();
    single["performance"] = serde_json::json!([{
        "time_s": 0.0, "type": "strike",
        "position_normalized": edge_hard["position_normalized"], "speed_m_s": edge_hard["speed_m_s"]
    }]);
    single["render"]["duration_s"] = 0.4.into();
    let (st, one) = srv.post_json("/api/render", &single.to_string());
    assert_eq!(st, 200);
    assert_eq!(one["wav_base64"], edge_hard["wav_base64"]);
}

/// 세대 번호: 앞 요청이 계산하는 동안 두 요청이 더 오면, 기다리던 요청은 계산 없이 409로 버려지고
/// 계산을 마친 첫 요청도 더 새 요청이 있어 409, 마지막 요청만 200이다.
#[test]
fn serve_drops_superseded_render_requests() {
    let srv = Server::start();
    let spec = studio_draft_spec().to_string();
    let statuses: Vec<u16> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..3)
            .map(|i| {
                let (srv, spec) = (&srv, &spec);
                s.spawn(move || {
                    std::thread::sleep(Duration::from_millis(150 * i));
                    srv.post_json("/api/render", spec).0
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(statuses, [409, 409, 200]);
}

/// G3-3: 장력장 API. 균일 막은 상수, 러그 막은 최대원리 안에서 러그 0 쪽이 가장 높고, 평균이 안 맞으면 400.
#[test]
fn serve_tension_field_for_the_heatmap() {
    let server = Server::start();
    let mut spec: serde_json::Value = serde_json::from_str(ignd_cli_default_spec()).unwrap();
    let lugs = [
        3600.0, 3000.0, 3000.0, 3000.0, 3000.0, 3000.0, 3000.0, 3000.0,
    ];
    spec["instrument"]["batter"]["lug_tensions_n_per_m"] = serde_json::json!(lugs);
    spec["instrument"]["batter"]["tension_n_per_m"] = 3075.0.into();
    let (status, v) = server.post_json(
        "/api/tension-field",
        &serde_json::json!({ "spec": spec }).to_string(),
    );
    assert_eq!(status, 200, "{v}");
    let r = &v["resonant"];
    assert_eq!(r["min"], 3000.0);
    assert_eq!(r["max"], 3000.0);
    let b = &v["batter"];
    let pts = b["points"].as_array().unwrap();
    assert!(pts.len() > 1000);
    let (lo, hi) = (b["min"].as_f64().unwrap(), b["max"].as_f64().unwrap());
    assert!(lo >= 3000.0 * (1.0 - 1e-9) && hi <= 3600.0 * (1.0 + 1e-9) && hi > lo);
    // 가장 높은 노드는 러그 0(+x) 쪽 가장자리
    let top = pts
        .iter()
        .max_by(|a, b| a[2].as_f64().unwrap().total_cmp(&b[2].as_f64().unwrap()))
        .unwrap();
    assert!(
        top[0].as_f64().unwrap() > 0.15 && top[1].as_f64().unwrap().abs() < 0.02,
        "{top:?}"
    );
    spec["instrument"]["batter"]["tension_n_per_m"] = 3000.0.into();
    let (status, v) = server.post_json(
        "/api/tension-field",
        &serde_json::json!({ "spec": spec }).to_string(),
    );
    assert_eq!(status, 400);
    assert!(v["error"].as_str().unwrap().contains("8러그 평균"));
    let (status, _) = server.request("GET", "/api/tension-field", &[], "");
    assert_eq!(status, 405);
}

/// 프리셋 없는 명세(draft, 방·마이크 믹스). 화면이 프리셋 전용이 되기 전의 스튜디오 기본 명세이고,
/// 서버 API가 이런 명세를 계속 받는지 보는 데 쓴다.
fn studio_draft_spec() -> &'static str {
    r#"{
  "schema_version": "0.2-g1",
  "mode": "realistic",
  "instrument": {
    "id": "snare-14x5.5",
    "type": "membrane.snare",
    "diameter_m": 0.3556,
    "depth_m": 0.1397,
    "batter": { "tension_n_per_m": 3600.0, "area_density_kg_m2": 0.353 },
    "resonant": { "tension_n_per_m": 4200.0, "area_density_kg_m2": 0.106 },
    "strainer": { "engaged": true, "wire_count": 20, "wire_tension_n": 5.0,
                  "wire_density_kg_m": 0.003, "wire_length_m": 0.33, "preload_m": 0.0 },
    "position_m": [3.6, 3.0, 0.65],
    "head_damping": "literature"
  },
  "performance": [
    { "time_s": 0.0, "type": "strike", "position_normalized": [0.0, 0.3], "speed_m_s": 5.0 }
  ],
  "render": { "sample_rate_hz": 48000, "duration_s": 0.6, "quality": "draft" },
  "room": { "preset": "recording_studio", "dimensions_m": [8.0, 6.0, 3.5] },
  "microphones": [
    { "id": "top", "position_m": [3.702, 3.071, 0.71], "direction": [-0.739, -0.514, -0.435], "pattern": "cardioid" },
    { "id": "bottom", "position_m": [3.702, 2.929, 0.45], "direction": [-0.738, 0.514, 0.437], "pattern": "cardioid",
      "invert_polarity": true },
    { "id": "room", "position_m": [5.6, 4.3, 1.6], "direction": [-0.779, -0.506, -0.37], "pattern": "omni" }
  ],
  "mix": { "top": 0.0, "bottom": -3.0, "room": -6.0 }
}
"#
}

fn ignd_cli_default_spec() -> &'static str {
    r#"{"schema_version":"0.2-g1","mode":"realistic","instrument":{"id":"s","type":"membrane.snare","diameter_m":0.3556,"depth_m":0.1397,"batter":{"tension_n_per_m":3000.0,"area_density_kg_m2":0.353},"resonant":{"tension_n_per_m":3000.0,"area_density_kg_m2":0.106},"strainer":{"engaged":true,"wire_count":20,"wire_tension_n":5.0,"wire_density_kg_m":0.003,"wire_length_m":0.33,"preload_m":0.0}},"performance":[{"time_s":0.0,"type":"strike","position_normalized":[0.0,0.3],"speed_m_s":5.0}],"render":{"sample_rate_hz":48000,"duration_s":0.6,"quality":"draft"}}"#
}

/// G4-3: 방 프리셋 목록과, 방·마이크 명세의 렌더 응답에 마이크 트랙·믹스가 CLI 파일과 같은 바이트로 들어간다.
#[test]
fn serve_room_presets_and_mic_tracks() {
    let server = Server::start();
    let (status, body) = server.request("GET", "/api/room-presets", &[], "");
    assert_eq!(status, 200);
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = v["presets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["cathedral", "practice_room", "recording_studio", "anechoic"]
    );
    assert_eq!(v["faces"].as_array().unwrap().len(), 6);

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/snare_room_studio.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let (status, r) = server.post_json(
        "/api/render",
        &format!(r#"{{"spec": {text}, "unhinged": false}}"#),
    );
    assert_eq!(status, 200, "{r}");
    let rec = &r["recording"];
    let tracks = rec["tracks"].as_array().unwrap();
    assert_eq!(tracks.len(), 3);
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("serve_room.wav");
    let cli = Command::new(env!("CARGO_BIN_EXE_ignd"))
        .args([
            "render",
            path.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(cli.status.success());
    for t in tracks {
        let id = t["id"].as_str().unwrap();
        let file = std::fs::read(out.with_extension(format!("{id}.wav"))).unwrap();
        assert!(unbase64(t["wav_base64"].as_str().unwrap()) == file, "{id}");
    }
    let mix = std::fs::read(out.with_extension("mix.wav")).unwrap();
    assert!(unbase64(rec["mix"]["wav_base64"].as_str().unwrap()) == mix);
    assert!(unbase64(r["wav_base64"].as_str().unwrap()) == std::fs::read(&out).unwrap());

    // 방이 없는 명세는 recording이 null
    let (status, r) = server.post_json(
        "/api/render",
        &format!(r#"{{"spec": {}}}"#, ignd_cli_default_spec()),
    );
    assert_eq!(status, 200);
    assert!(r["recording"].is_null());
}

/// 방향 전환 P1(b): 오래 걸리는 프리셋 렌더 A가 도는 중에 렌더 B가 오면, A의 솔버가 바로 끊겨 409가 되고
/// B가 곧 시작한다. 기준(등록): B를 보낸 뒤 A 응답까지 ≤ 1 s, B 응답까지 ≤ 5 s.
#[test]
fn serve_cancels_a_long_render_when_a_new_one_arrives() {
    let srv = Server::start();
    let mut long: serde_json::Value = serde_json::from_str(ignd_cli_default_spec()).unwrap();
    long["render"]["preset"] = "research_close_mic".into();
    long["render"]["quality"] = "production".into();
    let (long, short) = (long.to_string(), ignd_cli_default_spec().to_string());
    let (a, b) = std::thread::scope(|s| {
        let srv = &srv;
        let a = s.spawn(|| {
            let r = srv.post_json("/api/render", &long);
            (r.0, std::time::Instant::now())
        });
        std::thread::sleep(Duration::from_secs(1));
        let sent = std::time::Instant::now();
        let b = s.spawn(move || {
            let r = srv.post_json("/api/render", &short);
            (r.0, sent.elapsed())
        });
        let (a_status, a_done) = a.join().unwrap();
        let (b_status, b_time) = b.join().unwrap();
        ((a_status, a_done.duration_since(sent)), (b_status, b_time))
    });
    println!(
        "방향 전환 P1(b): A {} 응답까지 {:.0} ms, B {} 응답까지 {:.0} ms",
        a.0,
        a.1.as_secs_f64() * 1e3,
        b.0,
        b.1.as_secs_f64() * 1e3
    );
    assert_eq!((a.0, b.0), (409, 200));
    assert!(a.1 <= Duration::from_secs(1), "{:?}", a.1);
    assert!(b.1 <= Duration::from_secs(5), "{:?}", b.1);
}
