//! `ignd serve`: G1.5 초경량 로컬 패드(기획서 10.2·10.3절). 표준 라이브러리만 쓰는 작은 HTTP/1.1 서버.
//!
//! - 127.0.0.1에만 묶는다. Host 헤더가 `127.0.0.1:<포트>`나 `localhost:<포트>`가 아니면 403이다
//!   (DNS 리바인딩 방어). POST는 `Content-Type: application/json`만 받는다. 브라우저에서 다른
//!   사이트가 보내는 단순 요청은 이 헤더를 붙일 수 없다.
//! - 연결마다 스레드 하나, 응답 하나 뒤에 닫는다(`Connection: close`).
//! - 렌더는 종류(단타, 프리뷰)마다 한 번에 하나씩 돈다. 요청마다 세대 번호를 받고, 차례가 왔을 때
//!   더 새 요청이 있으면 계산하지 않고 409로 버린다. 이미 시작한 솔버는 끝까지 돈다(중간 취소 없음).
//! - 화면 파일(`studio/`)은 바이너리에 들어 있어 어느 폴더에서 실행해도 된다.
use ignd_core::analysis::diagnose;
use ignd_core::performance::CANCELLED;
use ignd_core::render::FULL_SCALE_PA;
use ignd_core::snare_render::render_snare_cancellable;
use ignd_core::snare_spec::{self, Event, Preset, Quality, SnareSpec};
use ignd_core::spec::SAMPLE_RATE_HZ;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 7878;
const MAX_BODY: usize = 1 << 20;
const MAX_HEADER: usize = 16 * 1024;

const INDEX_HTML: &str = include_str!("../../../studio/index.html");
const STYLE_CSS: &str = include_str!("../../../studio/style.css");
const APP_JS: &str = include_str!("../../../studio/app.js");

/// `/api/default`: 스튜디오 기본 명세. 연구용 프리셋의 예제 그대로다
/// (experiments/log.md "스튜디오를 연구용 프리셋 전용으로"). 화면은 프리셋 전용이지만,
/// 서버 API는 프리셋 없는 명세(draft, 방·마이크)도 계속 받는다.
pub const DEFAULT_SPEC: &str = include_str!("../../../examples/snare_research_close_mic.json");

/// 프리뷰 캐시: 위치 2 × 세기 3, 각 0.4 s. 기본은 draft, 연구용 프리셋은 production 그대로.
pub const PREVIEW_S: f64 = 0.4;
/// `center`는 이름만 남았고 자리는 안쪽 0.3R이다(experiments/log.md "키 중앙의 타격 자리"). 한가운데(r = 0)는
/// 축대칭 모드만 울려 울림이 가장 짧다.
const PREVIEW_POSITIONS: [(&str, [f64; 2]); 2] = [("center", [0.0, 0.3]), ("edge", [0.0, 0.8])];
const PREVIEW_SPEEDS: [(&str, f64); 3] = [("soft", 1.0), ("mid", 5.0), ("hard", 10.0)];
pub const PREVIEW_NOTICE: &str =
    "프리뷰는 단축 근사(draft)입니다: 0.4 s, 내부 48 kHz(고역 에일리어싱이 남음)";
/// 연구용 프리셋 프리뷰의 안내(experiments/log.md "연구용 프리셋의 연주용 미리듣기 캐시" C6)
pub const PRESET_PREVIEW_NOTICE: &str = "연구용 프리셋, 게이트 미통과, 가상 근접 마이크 믹스(Dry 아님). \
프리뷰는 production 그대로 렌더한 0.4 s 단타입니다. 키 연주는 미리 렌더한 한 타의 재생이라, 겹쳐 쳐도 \
앞 타가 남은 막을 다시 치는 연타의 물리가 아닙니다";

struct State {
    port: u16,
    render_gen: AtomicU64,
    preview_gen: AtomicU64,
    render_lock: Mutex<()>,
    preview_lock: Mutex<()>,
    /// 진행 중인 렌더·프리뷰 솔버의 취소 플래그. 같은 종류의 새 요청이 오면 올린다.
    render_cancel: Mutex<Option<Arc<AtomicBool>>>,
    preview_cancel: Mutex<Option<Arc<AtomicBool>>>,
}

/// 새 취소 플래그를 걸고, 걸려 있던(진행 중인) 이전 솔버의 플래그를 올린다.
fn take_turn(slot: &Mutex<Option<Arc<AtomicBool>>>) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let mut cur = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = cur.replace(Arc::clone(&flag)) {
        old.store(true, Ordering::SeqCst);
    }
    flag
}

pub fn run(port: u16) -> Result<(), String> {
    let listener =
        TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("127.0.0.1:{port}: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let mut out = std::io::stdout();
    writeln!(
        out,
        "ignd serve: http://127.0.0.1:{port}/ (이 컴퓨터에서만 열립니다. 끝내려면 Ctrl+C)"
    )
    .and_then(|()| out.flush())
    .map_err(|e| e.to_string())?;
    let state = Arc::new(State {
        port,
        render_gen: AtomicU64::new(0),
        preview_gen: AtomicU64::new(0),
        render_lock: Mutex::new(()),
        preview_lock: Mutex::new(()),
        render_cancel: Mutex::new(None),
        preview_cancel: Mutex::new(None),
    });
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let state = Arc::clone(&state);
        std::thread::spawn(move || handle(stream, &state));
    }
    Ok(())
}

struct Request {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

struct Response {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Response {
    fn json(status: u16, v: &Value) -> Self {
        Response {
            status,
            content_type: "application/json; charset=utf-8",
            body: v.to_string().into_bytes(),
        }
    }
    fn error(status: u16, msg: &str) -> Self {
        Self::json(status, &json!({ "error": msg }))
    }
    fn text(content_type: &'static str, body: &str) -> Self {
        Response {
            status: 200,
            content_type,
            body: body.as_bytes().to_vec(),
        }
    }
}

fn handle(mut stream: TcpStream, state: &State) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    let response = match read_request(&mut stream) {
        Ok(req) => route(&req, state),
        Err(r) => r,
    };
    let _ = write_response(&mut stream, &response);
}

fn read_request(stream: &mut TcpStream) -> Result<Request, Response> {
    let bad = |m: &str| Response::error(400, m);
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|_| bad("요청을 읽지 못했습니다"))?;
        if n == 0 {
            return Err(bad("요청이 끝나기 전에 연결이 닫혔습니다"));
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        head.push(line.trim_end().to_string());
        if head.iter().map(String::len).sum::<usize>() > MAX_HEADER {
            return Err(Response::error(431, "헤더가 너무 큽니다"));
        }
    }
    let first = head.first().ok_or_else(|| bad("빈 요청"))?;
    let mut parts = first.split(' ');
    let (Some(method), Some(target), Some(_)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(bad("요청 줄이 잘못됐습니다"));
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let headers: Vec<(String, String)> = head[1..]
        .iter()
        .filter_map(|h| h.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let length = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .map(|(_, v)| {
            v.parse::<usize>()
                .map_err(|_| bad("Content-Length가 잘못됐습니다"))
        })
        .transpose()?
        .unwrap_or(0);
    if length > MAX_BODY {
        return Err(Response::error(413, "본문이 1 MiB를 넘습니다"));
    }
    let mut body = vec![0; length];
    reader
        .read_exact(&mut body)
        .map_err(|_| bad("본문을 읽지 못했습니다"))?;
    Ok(Request {
        method: method.to_string(),
        path: path.to_string(),
        query: query.to_string(),
        headers,
        body,
    })
}

fn write_response(stream: &mut TcpStream, r: &Response) -> std::io::Result<()> {
    let reason = match r.status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    };
    let csp = if r.content_type.starts_with("text/html") {
        "Content-Security-Policy: default-src 'self'; img-src 'self' data:\r\n"
    } else {
        ""
    };
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n{csp}Connection: close\r\n\r\n",
        r.status,
        r.content_type,
        r.body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&r.body)?;
    stream.flush()
}

fn route(req: &Request, state: &State) -> Response {
    let host_ok = req.header("host").is_some_and(|h| {
        h == format!("127.0.0.1:{}", state.port) || h == format!("localhost:{}", state.port)
    });
    if !host_ok {
        return Response::error(403, "127.0.0.1 또는 localhost로만 접속할 수 있습니다");
    }
    let get = req.method == "GET";
    let post = req.method == "POST";
    if post
        && !req
            .header("content-type")
            .is_some_and(|c| c.starts_with("application/json"))
    {
        return Response::error(415, "POST는 Content-Type: application/json만 받습니다");
    }
    match req.path.as_str() {
        "/" | "/index.html" if get => Response::text("text/html; charset=utf-8", INDEX_HTML),
        "/style.css" if get => Response::text("text/css; charset=utf-8", STYLE_CSS),
        "/app.js" if get => Response::text("text/javascript; charset=utf-8", APP_JS),
        "/api/default" if get => Response::text("application/json; charset=utf-8", DEFAULT_SPEC),
        "/api/render" if post => api_render(req, state),
        "/api/preview-cache" if post => api_preview(req, state),
        "/api/tension-field" if post => api_tension_field(req),
        "/api/room-presets" if get => api_room_presets(),
        "/" | "/index.html" | "/style.css" | "/app.js" | "/api/default" | "/api/render"
        | "/api/preview-cache" | "/api/tension-field" | "/api/room-presets" => {
            Response::error(405, "이 경로는 다른 메서드를 씁니다")
        }
        _ => Response::error(404, "없는 경로입니다"),
    }
}

/// 본문은 SnareSpec 그대로이거나 `{"spec": SnareSpec, "unhinged": bool}`. 쿼리 `unhinged=1`도 받는다.
fn parse_spec(req: &Request) -> Result<SnareSpec, String> {
    let v: Value = serde_json::from_slice(&req.body).map_err(|e| format!("JSON 파싱 실패: {e}"))?;
    let query_unhinged = req
        .query
        .split('&')
        .any(|kv| kv == "unhinged=1" || kv == "unhinged=true");
    let (spec, unhinged) = match v.get("spec") {
        Some(spec) => (
            spec,
            match v.get("unhinged") {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err("unhinged는 true/false여야 합니다".into()),
            },
        ),
        None => (&v, false),
    };
    SnareSpec::from_json(&spec.to_string(), unhinged || query_unhinged)
}

fn lock(m: &Mutex<()>) -> MutexGuard<'_, ()> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn superseded(generation: u64) -> Response {
    Response::json(
        409,
        &json!({
            "error": "더 새 요청이 와서 이 요청은 버렸습니다",
            "superseded": true,
            "generation": generation,
        }),
    )
}

struct Rendered {
    wav: Vec<u8>,
    pressure: Vec<f64>,
    stats: Value,
    /// 방·마이크가 있을 때의 트랙(G4-3 듣기 선택)
    recording: Value,
    elapsed_ms: f64,
}

/// 마이크 트랙과 믹스를 WAV(0 dBFS = `mic::FULL_SCALE_PA`)로 담은 응답 항목
fn recording_json(rec: &ignd_core::snare_render::Recording) -> Result<Value, String> {
    use ignd_core::mic::FULL_SCALE_PA as MIC_FS;
    let peak = |x: &[f64]| x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let mut tracks = Vec::new();
    for ((id, x), d) in rec.tracks.iter().zip(&rec.diagnostics) {
        tracks.push(json!({
            "id": id,
            "peak_pa": peak(x),
            "diagnostics": d,
            "wav_base64": base64(&crate::wav_bytes(x, peak(x), MIC_FS)?),
        }));
    }
    let mix = match &rec.mix {
        Some(x) => json!({
            "peak_pa": peak(x),
            "wav_base64": base64(&crate::wav_bytes(x, peak(x), MIC_FS)?),
        }),
        None => Value::Null,
    };
    let room = &rec.room;
    Ok(json!({
        "dimensions_m": room.dimensions_m,
        "alpha": room.alpha,
        "max_order": room.max_order,
        "sabine_rt60_s": room.sabine_rt60_s(),
        "eyring_rt60_s": room.eyring_rt60_s(),
        "batter_center_m": rec.batter_center_m,
        "resonant_center_m": rec.resonant_center_m,
        "full_scale_pa": MIC_FS,
        "tracks": tracks,
        "mix": mix,
    }))
}

/// 방 프리셋 목록(스튜디오의 선택 상자와 기본 치수). 면 순서는 `room::FACES`.
fn api_room_presets() -> Response {
    use ignd_core::room::{RoomPreset, RoomSpec, FACES};
    let presets: Result<Vec<Value>, String> = RoomPreset::ALL
        .iter()
        .map(|p| {
            let room = RoomSpec {
                preset: Some(*p),
                dimensions_m: None,
                surfaces: None,
                max_order: None,
                air_absorption_np_per_m: None,
            }
            .resolve(true)?;
            Ok(json!({
                "name": p.name(),
                "dimensions_m": room.dimensions_m,
                "alpha": room.alpha,
                "max_order": room.max_order,
                "sabine_rt60_s": room.sabine_rt60_s(),
                "eyring_rt60_s": room.eyring_rt60_s(),
            }))
        })
        .collect();
    match presets {
        Ok(p) => Response::json(200, &json!({ "faces": FACES, "presets": p })),
        Err(e) => Response::error(500, &e),
    }
}

fn render_wav(spec: &SnareSpec, cancel: Option<&AtomicBool>) -> Result<Rendered, String> {
    let t0 = Instant::now();
    let r = render_snare_cancellable(spec, cancel)?;
    let full_scale = if spec.render.preset.is_some() {
        Preset::FULL_SCALE_PA
    } else {
        FULL_SCALE_PA
    };
    let wav = crate::wav_bytes(&r.pressure_pa, r.stats.peak_pressure_pa, full_scale)?;
    let recording = match &r.recording {
        Some(rec) => recording_json(rec)?,
        None => Value::Null,
    };
    Ok(Rendered {
        wav,
        recording,
        stats: serde_json::to_value(&r.stats).map_err(|e| e.to_string())?,
        pressure: r.pressure_pa,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1e3,
    })
}

fn api_render(req: &Request, state: &State) -> Response {
    let spec = match parse_spec(req) {
        Ok(s) => s,
        Err(e) => return Response::error(400, &e),
    };
    let generation = state.render_gen.fetch_add(1, Ordering::SeqCst) + 1;
    // 진행 중인 이전 렌더를 바로 끊는다(솔버가 32스텝마다 플래그를 본다).
    let cancel = take_turn(&state.render_cancel);
    let _turn = lock(&state.render_lock);
    if state.render_gen.load(Ordering::SeqCst) != generation {
        return superseded(generation);
    }
    let r = match render_wav(&spec, Some(&cancel)) {
        Ok(r) => r,
        Err(e) if e == CANCELLED => return superseded(generation),
        Err(e) => return Response::error(400, &e),
    };
    if state.render_gen.load(Ordering::SeqCst) != generation {
        return superseded(generation);
    }
    let (approximations, not_implemented, preset) = match spec.render.preset {
        Some(p) => (
            snare_spec::preset_approximations(&spec),
            snare_spec::preset_not_implemented(),
            json!({ "name": p.name(), "status": Preset::STATUS, "signal": Preset::SIGNAL }),
        ),
        None => (
            snare_spec::approximations(&spec),
            snare_spec::not_implemented(&spec),
            Value::Null,
        ),
    };
    Response::json(
        200,
        &json!({
            "generation": generation,
            "elapsed_ms": r.elapsed_ms,
            "sample_rate_hz": SAMPLE_RATE_HZ,
            "wav_base64": base64(&r.wav),
            "diagnosis": diagnose(&r.pressure, SAMPLE_RATE_HZ).ok(),
            "stats": r.stats,
            "preset": preset,
            "recording": r.recording,
            "approximations": approximations,
            "not_implemented": not_implemented,
        }),
    )
}

/// 두 막의 장력장(G3 히트맵): 받은 명세의 격자(`spec.params()`, 내부 샘플레이트는 quality를 따름:
/// draft 48 kHz, production·프리셋 96 kHz)에서 렌더와 같은 풀이로 구한 막 안 노드의 (x, y, T).
/// 러그가 없는 막은 균일 장력이다.
fn api_tension_field(req: &Request) -> Response {
    let spec = match parse_spec(req) {
        Ok(s) => s,
        Err(e) => return Response::error(400, &e),
    };
    let p = spec.params();
    let head = |batter: bool| -> Result<Value, String> {
        let points = ignd_core::snare::tension_field(&p, batter)?;
        let (lo, hi) = points
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(q.2), b.max(q.2)));
        let h = &if batter {
            &spec.instrument.batter
        } else {
            &spec.instrument.resonant
        };
        Ok(json!({
            "radius_m": p.radius_m,
            "tension_n_per_m": h.tension_n_per_m,
            "lug_tensions_n_per_m": h.lug_tensions_n_per_m,
            "min": lo,
            "max": hi,
            "points": points.iter().map(|q| [q.0, q.1, q.2]).collect::<Vec<_>>(),
        }))
    };
    match (head(true), head(false)) {
        (Ok(b), Ok(r)) => Response::json(200, &json!({ "batter": b, "resonant": r })),
        (Err(e), _) | (_, Err(e)) => Response::error(400, &e),
    }
}

/// 같은 악기로 위치 2 × 세기 3의 0.4 s 단타 여섯 개를 만든다. 기본은 draft이고,
/// 연구용 프리셋(production 전용)은 production 그대로 렌더한다(draft 근사를 따로 만들지 않음).
pub fn preview_specs(
    base: &SnareSpec,
) -> Result<Vec<(&'static str, &'static str, SnareSpec)>, String> {
    let quality = if base.render.preset.is_some() {
        Quality::Production
    } else {
        Quality::Draft
    };
    let mut out = Vec::new();
    for (pos_name, pos) in PREVIEW_POSITIONS {
        for (speed_name, speed) in PREVIEW_SPEEDS {
            let mut s = base.clone();
            // 방·마이크가 있으면 키 연주 캐시도 트랙과 믹스를 함께 만든다(듣기 선택을 따름).
            s.performance = vec![Event::Strike {
                time_s: 0.0,
                position_normalized: pos,
                speed_m_s: speed,
            }];
            s.render.duration_s = PREVIEW_S;
            s.render.quality = quality;
            s.validate()?;
            out.push((pos_name, speed_name, s));
        }
    }
    Ok(out)
}

fn api_preview(req: &Request, state: &State) -> Response {
    let specs = match parse_spec(req).and_then(|s| preview_specs(&s)) {
        Ok(s) => s,
        Err(e) => return Response::error(400, &e),
    };
    let preset = specs[0].2.render.preset;
    let generation = state.preview_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let cancel = take_turn(&state.preview_cancel);
    let _turn = lock(&state.preview_lock);
    if state.preview_gen.load(Ordering::SeqCst) != generation {
        return superseded(generation);
    }
    let t0 = Instant::now();
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(specs.len());
    // 작업 단위 병렬: 타격 하나 = 솔버 하나(한 스레드). 결과는 순서대로 모은다.
    let results: Vec<Mutex<Option<Result<Rendered, String>>>> =
        specs.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((_, _, spec)) = specs.get(i) else {
                    break;
                };
                let r = render_wav(spec, Some(&cancel));
                *results[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            });
        }
    });
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1e3;
    if state.preview_gen.load(Ordering::SeqCst) != generation {
        return superseded(generation);
    }
    let hits: Vec<Value> = specs
        .iter()
        .zip(results)
        .map(|((pos, strength, spec), r)| {
            let (position_normalized, speed_m_s) = match spec.performance[0] {
                Event::Strike {
                    position_normalized,
                    speed_m_s,
                    ..
                } => (position_normalized, speed_m_s),
                Event::SetStrainer { .. } => ([0.0; 2], 0.0),
            };
            let base = json!({
                "position": pos,
                "strength": strength,
                "position_normalized": position_normalized,
                "speed_m_s": speed_m_s,
            });
            let extra = match r.into_inner().unwrap_or_else(|e| e.into_inner()) {
                Some(Ok(r)) => json!({
                    "wav_base64": base64(&r.wav),
                    "elapsed_ms": r.elapsed_ms,
                    "peak_pressure_pa": r.stats["peak_pressure_pa"],
                    "recording": r.recording,
                }),
                Some(Err(e)) => json!({ "error": e }),
                None => json!({ "error": "계산되지 않았습니다" }),
            };
            let mut v = base;
            if let (Some(a), Value::Object(b)) = (v.as_object_mut(), extra) {
                a.extend(b);
            }
            v
        })
        .collect();
    Response::json(
        200,
        &json!({
            "generation": generation,
            "elapsed_ms": elapsed_ms,
            "workers": workers,
            "duration_s": PREVIEW_S,
            "quality": if preset.is_some() { "production" } else { "draft" },
            "notice": if preset.is_some() { PRESET_PREVIEW_NOTICE } else { PREVIEW_NOTICE },
            "preset": preset.map_or(Value::Null, |p| json!({ "name": p.name(), "status": Preset::STATUS, "signal": Preset::SIGNAL })),
            "hits": hits,
        }),
    )
}

/// 표준 base64(패딩 있음)
pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= c.len() {
                out.push(char::from(T[(n >> shift) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(i.as_bytes()), o);
        }
    }

    #[test]
    fn default_spec_and_preview_specs_are_valid() {
        let s = SnareSpec::from_json(DEFAULT_SPEC, false).unwrap();
        assert_eq!(s.render.preset, Some(Preset::ResearchCloseMic));
        assert!(s.room.is_none() && s.microphones.is_none());
        let p = preview_specs(&s).unwrap();
        assert_eq!(p.len(), 6);
        for (_, _, hit) in &p {
            assert_eq!(hit.render.quality, Quality::Production);
            assert_eq!(hit.render.duration_s, PREVIEW_S);
        }
        // 프리셋이 없으면 draft 근사다
        let mut dry = s.clone();
        dry.render.preset = None;
        for (_, _, hit) in preview_specs(&dry).unwrap() {
            assert_eq!(hit.render.quality, Quality::Draft);
        }
    }
}
