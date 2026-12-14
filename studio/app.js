// ignd 패드 (G1.5). 빌드 도구 없는 순수 JS. 서버 API: /api/default, /api/render, /api/preview-cache.
"use strict";

const $ = (id) => document.getElementById(id);
const pad = $("pad");
const g = pad.getContext("2d");

let spec = null;          // 지금 악기 설정(SnareSpec)
let audio = null;         // AudioContext는 첫 사용자 입력에서 만든다
let cache = null;         // { center: { soft, mid, hard }, edge: {...} } → AudioBuffer
let renderCtl = null;     // 패드 렌더 AbortController
let previewCtl = null;    // 프리뷰 AbortController
let previewTimer = 0;
let lastHit = null;       // 패드에 표시할 마지막 타격 [x, y]
const held = new Set();   // 누르고 있는 키(event.code)

const SPEEDS = { soft: 1, mid: 5, hard: 10 };
const POSITIONS = { center: [0, 0], edge: [0, 0.8] };
const MAX_R = 0.9;

function setStatus(text, error = false) {
  $("status").textContent = text;
  $("status").classList.toggle("error", error);
}

function ctx() {
  if (!audio) audio = new AudioContext();
  if (audio.state === "suspended") audio.resume();
  return audio;
}

function showLatency() {
  if (!audio) return;
  const out = audio.outputLatency;
  const base = audio.baseLatency;
  const ms = (v) => (Number.isFinite(v) ? (v * 1000).toFixed(1) + " ms" : "알 수 없음");
  $("latency").textContent = `출력 지연(outputLatency): ${ms(out)}, 기본 지연(baseLatency): ${ms(base)}`;
}

function b64ToBuffer(b64) {
  const s = atob(b64);
  const u = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) u[i] = s.charCodeAt(i);
  return u.buffer;
}

async function decode(b64) {
  return ctx().decodeAudioData(b64ToBuffer(b64));
}

function play(buffer) {
  const c = ctx();
  const src = c.createBufferSource();
  src.buffer = buffer;
  src.connect(c.destination);
  src.start();
  showLatency();
}

// ---------- 패드 ----------

function drawPad() {
  const w = pad.width, h = pad.height, cx = w / 2, cy = h / 2, R = w / 2 - 12;
  g.clearRect(0, 0, w, h);
  // 후프와 막
  g.fillStyle = "#e9e2d4";
  g.beginPath(); g.arc(cx, cy, R, 0, 2 * Math.PI); g.fill();
  g.lineWidth = 6; g.strokeStyle = "#8a8378"; g.stroke();
  // 아랫막 와이어(x 방향, 약한 선). 스트레이너가 꺼지면 점선
  const on = spec && spec.instrument.strainer.engaged;
  const len = spec ? spec.instrument.strainer.wire_length_m / spec.instrument.diameter_m : 0.9;
  g.strokeStyle = on ? "rgba(60, 55, 50, 0.35)" : "rgba(60, 55, 50, 0.15)";
  g.lineWidth = 1;
  g.setLineDash(on ? [] : [4, 4]);
  for (let k = -3; k <= 3; k++) {
    const y = cy + k * 6;
    g.beginPath(); g.moveTo(cx - len * R, y); g.lineTo(cx + len * R, y); g.stroke();
  }
  g.setLineDash([]);
  // 프리뷰 위치
  g.fillStyle = "rgba(31, 29, 26, 0.35)";
  for (const [x, y] of Object.values(POSITIONS)) {
    g.beginPath(); g.arc(cx + x * R, cy - y * R, 4, 0, 2 * Math.PI); g.fill();
  }
  // 허용 반경
  g.strokeStyle = "rgba(31, 29, 26, 0.12)";
  g.beginPath(); g.arc(cx, cy, MAX_R * R, 0, 2 * Math.PI); g.stroke();
  if (lastHit) {
    g.fillStyle = "#b4441f";
    g.beginPath(); g.arc(cx + lastHit[0] * R, cy - lastHit[1] * R, 7, 0, 2 * Math.PI); g.fill();
  }
}

function padPosition(ev) {
  const rect = pad.getBoundingClientRect();
  const sx = pad.width / rect.width;
  const px = (ev.clientX - rect.left) * sx, py = (ev.clientY - rect.top) * sx;
  const R = pad.width / 2 - 12;
  let x = (px - pad.width / 2) / R, y = (pad.height / 2 - py) / R;
  const r = Math.hypot(x, y);
  if (r > MAX_R) { x *= MAX_R / r; y *= MAX_R / r; }
  return [Number(x.toFixed(3)), Number(y.toFixed(3))];
}

function clickSpeed() {
  return Number(document.querySelector('input[name="speed"]:checked').value);
}

async function renderHit(position, speed) {
  if (renderCtl) renderCtl.abort();
  renderCtl = new AbortController();
  const s = structuredClone(spec);
  s.performance = [{ time_s: 0.0, type: "strike", position_normalized: position, speed_m_s: speed }];
  lastHit = position; drawPad();
  setStatus(`렌더 중… r/R ${Math.hypot(...position).toFixed(2)}, ${speed} m/s`);
  try {
    const res = await fetch("/api/render", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ spec: s, unhinged: $("unhinged").checked }),
      signal: renderCtl.signal,
    });
    const body = await res.json();
    if (res.status === 409) return; // 더 새 요청이 있음
    if (!res.ok) { setStatus(body.error, true); return; }
    play(await decode(body.wav_base64));
    setStatus(`렌더 ${(body.elapsed_ms / 1000).toFixed(2)} s (${s.render.quality}${body.preset ? ", 프리셋 " + body.preset.name : ""})`);
    showDiagnosis(body);
  } catch (e) {
    if (e.name !== "AbortError") setStatus(String(e), true);
  }
}

pad.addEventListener("pointerdown", (ev) => {
  ctx();
  renderHit(padPosition(ev), clickSpeed());
});

// ---------- 진단 ----------

const DIAG = [
  ["f01_hz", "f01", "Hz", 1],
  ["spectral_centroid_hz", "센트로이드", "Hz", 0],
  ["attack_rise_ms", "어택 10→90%", "ms", 2],
  ["crest_factor", "크레스트 팩터", "", 2],
  ["body_mid_db", "몸통/중역 (125–250 ÷ 500–1000)", "dB", 1],
  ["band_2k_10k_db", "2–10 kHz 비율", "dB", 1],
  ["lf_drop_db", "저역 감쇠 (0–20 → 80–100 ms)", "dB", 1],
  ["hf_drop_db", "고역 감쇠 (0–20 → 80–100 ms)", "dB", 1],
  ["q1_peak_ratio", "Q1 피크 비 (0–60 ÷ 0–3 ms)", "", 2],
  ["envelope_roughness", "2–10 kHz 엔벨로프 거칠기", "", 3],
];

function showDiagnosis(body) {
  const tbody = document.createElement("tbody");
  const row = (name, value) => {
    const tr = document.createElement("tr");
    const a = document.createElement("td"), b = document.createElement("td");
    a.textContent = name; b.textContent = value;
    tr.append(a, b); tbody.append(tr);
  };
  const d = body.diagnosis;
  if (!d) row("진단", "잴 수 없음(무음)");
  else for (const [key, name, unit, digits] of DIAG) {
    const v = d[key];
    row(name, v === null || v === undefined ? "잴 수 없음" : `${v.toFixed(digits)} ${unit}`.trim());
  }
  const st = body.stats;
  row("최대 음압", `${st.peak_pressure_pa.toFixed(2)} Pa`);
  row("와이어 접촉 수", String(st.wire_contacts));
  $("diag").replaceChildren(tbody);
  const ul = $("approx");
  ul.replaceChildren(...body.approximations.map((t) => {
    const li = document.createElement("li"); li.textContent = t; return li;
  }));
}

// ---------- 프리뷰 캐시 ----------

function schedulePreview() {
  clearTimeout(previewTimer);
  previewTimer = setTimeout(refreshPreview, 150);
}

async function refreshPreview() {
  if (previewCtl) previewCtl.abort();
  cache = null;
  if (spec.render.preset) {
    $("preview").textContent = "프리뷰 캐시: 연구용 프리셋은 production 전용이라 만들지 않습니다. 키 연주도 패드처럼 렌더합니다.";
    return;
  }
  previewCtl = new AbortController();
  $("preview").textContent = "프리뷰 캐시: 계산 중…";
  try {
    const res = await fetch("/api/preview-cache", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ spec, unhinged: $("unhinged").checked }),
      signal: previewCtl.signal,
    });
    const body = await res.json();
    if (res.status === 409) return;
    if (!res.ok) { $("preview").textContent = "프리뷰 캐시 실패: " + body.error; return; }
    const next = { center: {}, edge: {} };
    const errors = [];
    for (const hit of body.hits) {
      if (hit.error) { errors.push(`${hit.position}/${hit.strength}: ${hit.error}`); continue; }
      next[hit.position][hit.strength] = await decode(hit.wav_base64);
    }
    cache = next;
    $("preview").textContent = `프리뷰 캐시: 6타 ${(body.elapsed_ms / 1000).toFixed(2)} s (스레드 ${body.workers}개). ${body.notice}` +
      (errors.length ? ` 실패: ${errors.join("; ")}` : "");
  } catch (e) {
    if (e.name !== "AbortError") $("preview").textContent = "프리뷰 캐시 실패: " + e;
  }
}

// ---------- 키보드 ----------

const KEY_POSITION = { KeyF: "center", KeyJ: "center", KeyG: "edge", KeyH: "edge" };
const CAPTURED = new Set(["KeyF", "KeyJ", "KeyG", "KeyH", "KeyS", "KeyZ", "ShiftLeft", "AltLeft"]);

function keyStrength(ev) {
  if (ev.shiftKey || held.has("ShiftLeft")) return "hard";
  if (ev.altKey || held.has("AltLeft") || held.has("KeyZ")) return "soft";
  return "mid";
}

function typing(ev) {
  const t = ev.target;
  return t instanceof HTMLTextAreaElement || (t instanceof HTMLInputElement && t.type === "text");
}

window.addEventListener("keydown", (ev) => {
  if (typing(ev) || ev.metaKey || ev.ctrlKey) return;
  if (!CAPTURED.has(ev.code)) return;
  ev.preventDefault();
  held.add(ev.code);
  if (ev.repeat) return;
  ctx();
  const pos = KEY_POSITION[ev.code];
  if (pos) {
    const strength = keyStrength(ev);
    const buffer = cache && cache[pos][strength];
    lastHit = POSITIONS[pos]; drawPad();
    if (buffer) {
      play(buffer);
      setStatus(`프리뷰 ${pos === "center" ? "중앙" : "가장자리"} ${strength === "soft" ? "약" : strength === "hard" ? "강" : "중"}`);
    } else {
      renderHit(POSITIONS[pos], SPEEDS[strength]);
    }
  } else if (ev.code === "KeyS") {
    $("strainer").checked = !$("strainer").checked;
    applyControls();
  }
});

window.addEventListener("keyup", (ev) => {
  held.delete(ev.code);
  if (CAPTURED.has(ev.code) && !typing(ev)) ev.preventDefault();
});
window.addEventListener("blur", () => held.clear());

// ---------- 설정 ----------

function syncControls() {
  const i = spec.instrument;
  $("batter").value = i.batter.tension_n_per_m;
  $("resonant").value = i.resonant.tension_n_per_m;
  // 표시는 항상 명세의 실제 값(슬라이더 범위를 벗어나도)
  $("batterOut").textContent = i.batter.tension_n_per_m;
  $("resonantOut").textContent = i.resonant.tension_n_per_m;
  $("strainer").checked = i.strainer.engaged;
  $("preset").checked = Boolean(spec.render.preset);
  $("unhinged").checked = spec.mode === "unhinged";
  $("specText").value = JSON.stringify(spec, null, 2);
  drawPad();
}

// 체크박스·KeyS용. 장력은 읽지 않는다: 슬라이더 범위(1500–6000) 밖의 값(불러온 명세, --unhinged)을
// 슬라이더가 자른 값으로 덮어쓰면 안 되기 때문이다. 장력은 슬라이더를 움직였을 때만 바뀐다.
function applyControls() {
  const i = spec.instrument;
  i.strainer.engaged = $("strainer").checked;
  // 스트레이너는 처음부터 이 상태(전환 이벤트는 패드에서 쓰지 않음)
  spec.performance = spec.performance.filter((e) => e.type === "strike");
  if ($("preset").checked) {
    spec.render.preset = "research_close_mic";
    spec.render.quality = "production";
  } else {
    delete spec.render.preset;
    spec.render.quality = "draft";
  }
  spec.mode = $("unhinged").checked ? "unhinged" : "realistic";
  syncControls();
  schedulePreview();
}

for (const id of ["batter", "resonant"]) {
  $(id).addEventListener("input", () => {
    spec.instrument[id].tension_n_per_m = Number($(id).value);
    applyControls();
  });
}
for (const id of ["strainer", "preset", "unhinged"]) {
  $(id).addEventListener("change", applyControls);
}

$("copy").addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText($("specText").value);
    setStatus("명세 JSON을 복사했습니다");
  } catch (e) {
    $("specText").select();
    setStatus("복사 권한이 없어 글을 선택해 두었습니다. Cmd+C로 복사하세요", true);
  }
});

$("load").addEventListener("click", () => {
  try {
    const s = JSON.parse($("specText").value);
    if (!s.instrument || !s.render) throw new Error("instrument와 render가 있는 SnareSpec이어야 합니다");
    spec = s;
    syncControls();
    schedulePreview();
    setStatus("명세를 불러왔습니다. 검증은 서버가 합니다");
  } catch (e) {
    setStatus("불러오기 실패: " + e.message, true);
  }
});

async function init() {
  try {
    spec = await (await fetch("/api/default")).json();
    syncControls();
    setStatus("패드를 클릭하거나 F/J/G/H를 누르세요");
    refreshPreview();
  } catch (e) {
    setStatus("서버에 연결하지 못했습니다: " + e, true);
  }
}

drawPad();
init();
