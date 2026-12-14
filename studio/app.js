// ignd 패드 (G1.5 + G3). 빌드 도구 없는 순수 JS.
// 서버 API: /api/default, /api/render, /api/preview-cache, /api/tension-field.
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

// ---------- 키맵 (keymap.json) ----------

const KEY_ACTIONS = {
  center: "중앙 치기",
  edge: "가장자리 치기",
  hard: "강타 (누른 채)",
  soft: "약타 (누른 채)",
  strainer: "스트레이너 켜기/끄기",
};
const BASE_BINDINGS = [
  { code: "KeyF", action: "center" },
  { code: "KeyJ", action: "center" },
  { code: "KeyG", action: "edge" },
  { code: "KeyH", action: "edge" },
  { code: "ShiftLeft", action: "hard" },
  { code: "ShiftRight", action: "hard" },
  { code: "KeyS", action: "strainer" },
];
const KEYMAP_PRESETS = {
  alt: { version: 1, name: "alt", bindings: [...BASE_BINDINGS,
    { code: "AltLeft", action: "soft" }, { code: "AltRight", action: "soft" }] },
  ghost: { version: 1, name: "ghost", bindings: [...BASE_BINDINGS, { code: "KeyZ", action: "soft" }] },
};
const KEYMAP_STORAGE = "ignd.keymap.v1";
const CODE_RE = /^[A-Za-z][A-Za-z0-9]{0,31}$/;

let keymap = structuredClone(KEYMAP_PRESETS.alt);
let capturing = null;       // { index } 바꾸기 또는 { action } 추가: 다음 키 입력을 받는다

// 들어온 JSON을 검사해 깨끗한 keymap을 돌려준다(모르는 필드, 중복 키, 모르는 동작은 거부).
function parseKeymap(v) {
  if (!v || typeof v !== "object" || Array.isArray(v)) throw new Error("JSON 객체여야 합니다");
  for (const k of Object.keys(v)) {
    if (!["version", "name", "bindings"].includes(k)) throw new Error(`모르는 필드: ${k}`);
  }
  if (v.version !== 1) throw new Error("version은 1이어야 합니다");
  if (v.name !== undefined && (typeof v.name !== "string" || v.name.length > 40)) {
    throw new Error("name은 40자 이하 문자열이어야 합니다");
  }
  if (!Array.isArray(v.bindings) || v.bindings.length === 0 || v.bindings.length > 64) {
    throw new Error("bindings는 1–64개 배열이어야 합니다");
  }
  const seen = new Set();
  const bindings = v.bindings.map((b, i) => {
    if (!b || typeof b !== "object") throw new Error(`bindings[${i}]가 객체가 아닙니다`);
    for (const k of Object.keys(b)) {
      if (!["code", "action"].includes(k)) throw new Error(`bindings[${i}]의 모르는 필드: ${k}`);
    }
    if (typeof b.code !== "string" || !CODE_RE.test(b.code)) {
      throw new Error(`bindings[${i}].code가 KeyboardEvent.code 꼴이 아닙니다`);
    }
    if (!(b.action in KEY_ACTIONS)) throw new Error(`bindings[${i}].action을 모릅니다: ${b.action}`);
    if (seen.has(b.code)) throw new Error(`같은 키가 두 번 있습니다: ${b.code}`);
    seen.add(b.code);
    return { code: b.code, action: b.action };
  });
  const out = { version: 1, bindings };
  if (v.name !== undefined) out.name = v.name;
  return out;
}

function keymapStatus(text, error = false) {
  $("keymapStatus").textContent = text;
  $("keymapStatus").classList.toggle("error", error);
}

function presetOf(map) {
  const key = (m) => JSON.stringify(m.bindings.map((b) => b.code + ":" + b.action).sort());
  for (const [name, p] of Object.entries(KEYMAP_PRESETS)) if (key(p) === key(map)) return name;
  return "custom";
}

function saveKeymap() {
  try {
    localStorage.setItem(KEYMAP_STORAGE, JSON.stringify(keymap));
  } catch (e) {
    keymapStatus("브라우저 저장소에 쓰지 못했습니다(이 탭에서만 유지): " + e.message, true);
  }
}

function setKeymap(map, message) {
  keymap = map;
  capturing = null;
  held.clear();
  saveKeymap();
  renderKeymap();
  if (message) keymapStatus(message);
}

function keyLabel(code) {
  return code.replace(/^Key/, "").replace(/^Digit/, "").replace(/Left$/, "(왼)").replace(/Right$/, "(오른)");
}

function renderKeymap() {
  $("keymapPreset").value = presetOf(keymap);
  const tbody = document.createElement("tbody");
  keymap.bindings.forEach((b, i) => {
    const tr = document.createElement("tr");
    const act = document.createElement("td");
    act.textContent = KEY_ACTIONS[b.action];
    const key = document.createElement("td");
    const k = document.createElement("kbd");
    if (capturing && capturing.index === i) {
      key.className = "capturing";
      key.textContent = "새 키를 누르세요 (Esc 취소)";
    } else {
      k.textContent = keyLabel(b.code);
      k.title = b.code;
      key.append(k);
    }
    const tools = document.createElement("td");
    const change = document.createElement("button");
    change.type = "button"; change.textContent = "바꾸기";
    change.addEventListener("click", () => { capturing = { index: i }; renderKeymap(); });
    const del = document.createElement("button");
    del.type = "button"; del.textContent = "삭제";
    del.addEventListener("click", () => {
      const next = structuredClone(keymap);
      next.bindings.splice(i, 1);
      next.name = "custom";
      if (next.bindings.length === 0) { keymapStatus("키가 하나는 있어야 합니다", true); return; }
      setKeymap(next, `${keyLabel(b.code)} 삭제`);
    });
    tools.append(change, del);
    tr.append(act, key, tools);
    tbody.append(tr);
  });
  if (capturing && capturing.action) {
    const tr = document.createElement("tr");
    const a = document.createElement("td"), b = document.createElement("td"), c = document.createElement("td");
    a.textContent = KEY_ACTIONS[capturing.action];
    b.className = "capturing";
    b.textContent = "새 키를 누르세요 (Esc 취소)";
    tr.append(a, b, c);
    tbody.append(tr);
  }
  $("keymapTable").replaceChildren(tbody);
  // 패드 아래 안내
  const keysOf = (action) => keymap.bindings.filter((x) => x.action === action).map((x) => keyLabel(x.code));
  const help = $("keysHelp");
  help.replaceChildren();
  const part = (keys, text) => {
    if (!keys.length) return;
    keys.forEach((k, j) => {
      if (j) help.append("/");
      const e = document.createElement("kbd"); e.textContent = k; help.append(e);
    });
    help.append(` ${text}. `);
  };
  part(keysOf("center"), "중앙");
  part(keysOf("edge"), "가장자리");
  part(keysOf("hard"), "누른 채 치면 강타");
  part(keysOf("soft"), "누른 채 치면 약타");
  part(keysOf("strainer"), "스트레이너 켜기/끄기");
}

function captureKey(ev) {
  ev.preventDefault();
  if (ev.code === "Escape") { capturing = null; renderKeymap(); keymapStatus("키 지정을 취소했습니다"); return; }
  if (!CODE_RE.test(ev.code)) { keymapStatus(`이 키는 쓸 수 없습니다: ${ev.code || "(코드 없음)"}`, true); return; }
  const next = structuredClone(keymap);
  const other = next.bindings.findIndex((b, i) => b.code === ev.code && !(capturing.index === i));
  if (other >= 0) {
    keymapStatus(`${keyLabel(ev.code)}는 이미 "${KEY_ACTIONS[next.bindings[other].action]}"에 쓰고 있습니다`, true);
    return;
  }
  next.name = "custom";
  if (capturing.action) next.bindings.push({ code: ev.code, action: capturing.action });
  else next.bindings[capturing.index].code = ev.code;
  setKeymap(next, `${keyLabel(ev.code)} 지정`);
}

function loadKeymap() {
  let stored = null;
  try { stored = localStorage.getItem(KEYMAP_STORAGE); } catch (e) { stored = null; }
  if (!stored) { renderKeymap(); keymapStatus("기본 키맵(Alt 약타)"); return; }
  try {
    keymap = parseKeymap(JSON.parse(stored));
    renderKeymap();
    keymapStatus("저장된 키맵을 불러왔습니다");
  } catch (e) {
    keymap = structuredClone(KEYMAP_PRESETS.alt);
    renderKeymap();
    keymapStatus("저장된 키맵이 깨져 기본값을 씁니다: " + e.message, true);
  }
}

for (const [action, name] of Object.entries(KEY_ACTIONS)) {
  const o = document.createElement("option");
  o.value = action; o.textContent = name;
  $("keyAction").append(o);
}
$("keyAdd").addEventListener("click", () => { capturing = { action: $("keyAction").value }; renderKeymap(); });
$("keymapPreset").addEventListener("change", () => {
  const name = $("keymapPreset").value;
  if (KEYMAP_PRESETS[name]) setKeymap(structuredClone(KEYMAP_PRESETS[name]), `프리셋: ${$("keymapPreset").selectedOptions[0].textContent}`);
});
$("keyReset").addEventListener("click", () => setKeymap(structuredClone(KEYMAP_PRESETS.alt), "기본값으로 되돌렸습니다"));
$("keyExport").addEventListener("click", () => {
  const blob = new Blob([JSON.stringify(keymap, null, 2) + "\n"], { type: "application/json" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = "keymap.json";
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 0);
  keymapStatus("keymap.json을 내보냈습니다");
});
$("keyImport").addEventListener("click", () => $("keyFile").click());
$("keyFile").addEventListener("change", async () => {
  const f = $("keyFile").files[0];
  $("keyFile").value = "";
  if (!f) return;
  try {
    if (f.size > 64 * 1024) throw new Error("64 KB보다 큽니다");
    setKeymap(parseKeymap(JSON.parse(await f.text())), `${f.name}을 가져왔습니다`);
  } catch (e) {
    keymapStatus("가져오기 실패: " + e.message, true);
  }
});

// ---------- 키보드 ----------

function bindingOf(code) {
  return keymap.bindings.find((b) => b.code === code);
}

function keyStrength() {
  const holding = (action) => [...held].some((c) => { const b = bindingOf(c); return b && b.action === action; });
  if (holding("hard")) return "hard";
  if (holding("soft")) return "soft";
  return "mid";
}

function typing(ev) {
  const t = ev.target;
  return t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement ||
    (t instanceof HTMLInputElement && (t.type === "text" || t.type === "number"));
}

window.addEventListener("keydown", (ev) => {
  if (capturing) { captureKey(ev); return; }
  if (typing(ev) || ev.metaKey || ev.ctrlKey) return;
  const binding = bindingOf(ev.code);
  if (!binding) return;
  ev.preventDefault();
  held.add(ev.code);
  if (ev.repeat) return;
  ctx();
  const pos = binding.action === "center" || binding.action === "edge" ? binding.action : null;
  if (pos) {
    const strength = keyStrength();
    const buffer = cache && cache[pos][strength];
    lastHit = POSITIONS[pos]; drawPad();
    if (buffer) {
      play(buffer);
      setStatus(`프리뷰 ${pos === "center" ? "중앙" : "가장자리"} ${strength === "soft" ? "약" : strength === "hard" ? "강" : "중"}`);
    } else {
      renderHit(POSITIONS[pos], SPEEDS[strength]);
    }
  } else if (binding.action === "strainer") {
    $("strainer").checked = !$("strainer").checked;
    applyControls();
  }
});

window.addEventListener("keyup", (ev) => {
  held.delete(ev.code);
  if (!capturing && bindingOf(ev.code) && !typing(ev)) ev.preventDefault();
});
window.addEventListener("blur", () => held.clear());

// ---------- 8러그와 장력 히트맵 ----------

const LUG_MIN = 500, LUG_MAX = 10000;
// 순차 척도: 파란색 한 색상, 낮은 장력 = 밝음, 높은 장력 = 어두움
const RAMP = ["#cce3fd", "#b6d5f8", "#9dc8f7", "#84b9f3", "#6aabf1", "#519ced", "#338ced",
  "#257de0", "#2370cd", "#1b64be", "#1757ac", "#0f4a96", "#0e3d7e"];
const heat = $("heat");
const hg = heat.getContext("2d");
let lugHead = "batter";
let field = null;           // /api/tension-field 응답
let fieldCtl = null;
let fieldTimer = 0;
let heatGeom = null;        // 그린 격자: { scale, cx, cy, h, points }

// Rust의 tension::lug_mean과 같은 순서의 합
function lugMean(l) {
  let s = 0;
  for (const t of l) s += t;
  return s / 8;
}

function headSpec(h = lugHead) {
  return spec.instrument[h];
}

function buildLugControls() {
  const box = $("lugs");
  for (let m = 0; m < 8; m++) {
    const label = document.createElement("label");
    const deg = m * 45;
    label.append(`러그 ${m} (${deg}°${m === 0 ? ", 와이어 쪽" : ""}) `);
    const out = document.createElement("output");
    out.id = `lugOut${m}`;
    label.append(out, " N/m");
    const r = document.createElement("input");
    r.type = "range"; r.min = LUG_MIN; r.max = LUG_MAX; r.step = 10; r.id = `lug${m}`;
    r.addEventListener("input", () => {
      const hs = headSpec();
      if (!hs.lug_tensions_n_per_m) return;
      hs.lug_tensions_n_per_m[m] = Number(r.value);
      hs.tension_n_per_m = lugMean(hs.lug_tensions_n_per_m);
      applyControls();
    });
    label.append(r);
    box.append(label);
  }
}

function syncLugs() {
  const hs = headSpec();
  const lugs = hs.lug_tensions_n_per_m;
  $("lugOn").checked = Boolean(lugs);
  $("lugs").classList.toggle("off", !lugs);
  $("lugEven").disabled = !lugs;
  for (let m = 0; m < 8; m++) {
    const v = lugs ? lugs[m] : hs.tension_n_per_m;
    $(`lug${m}`).value = v;
    $(`lug${m}`).disabled = !lugs;
    $(`lugOut${m}`).textContent = String(v);
  }
}

function scheduleField() {
  clearTimeout(fieldTimer);
  fieldTimer = setTimeout(refreshField, 120);
}

async function refreshField() {
  if (fieldCtl) fieldCtl.abort();
  fieldCtl = new AbortController();
  try {
    const res = await fetch("/api/tension-field", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ spec, unhinged: $("unhinged").checked }),
      signal: fieldCtl.signal,
    });
    const body = await res.json();
    if (!res.ok) { field = null; drawHeat(); $("heatInfo").textContent = "장력장 실패: " + body.error; $("heatInfo").classList.add("error"); return; }
    field = body;
    $("heatInfo").classList.remove("error");
    drawHeat();
  } catch (e) {
    if (e.name !== "AbortError") { $("heatInfo").textContent = "장력장 실패: " + e; $("heatInfo").classList.add("error"); }
  }
}

function rampColor(t) {
  const x = Math.min(1, Math.max(0, t)) * (RAMP.length - 1);
  return RAMP[Math.round(x)];
}

function fieldSummary(f) {
  const lugs = f.lug_tensions_n_per_m;
  const what = lugs ? "러그별" : "균일";
  return `${lugHead === "batter" ? "윗막" : "아랫막"} ${what}: 평균 ${f.tension_n_per_m.toFixed(1)} N/m, 막 안 ${f.min.toFixed(1)}–${f.max.toFixed(1)} N/m. 칸에 마우스를 올리면 그 자리 값을 보여 줍니다.`;
}

function drawHeat() {
  const w = heat.width, cx = w / 2, cy = w / 2, R = w / 2 - 26;
  hg.clearRect(0, 0, w, w);
  const f = field && field[lugHead];
  if (!f) { heatGeom = null; $("heatMin").textContent = ""; $("heatMax").textContent = ""; return; }
  const scale = R / f.radius_m;
  // 격자 간격: x 좌표의 가장 작은 양의 차
  const xs = [...new Set(f.points.map((p) => p[0]))].sort((a, b) => a - b);
  let h = Infinity;
  for (let i = 1; i < xs.length; i++) h = Math.min(h, xs[i] - xs[i - 1]);
  const span = f.max - f.min;
  const cell = h * scale;
  for (const [x, y, t] of f.points) {
    hg.fillStyle = span > 0 ? rampColor((t - f.min) / span) : RAMP[6];
    hg.fillRect(cx + x * scale - cell / 2, cy - y * scale - cell / 2, cell + 0.5, cell + 0.5);
  }
  // 후프와 러그
  hg.strokeStyle = "#8a8378"; hg.lineWidth = 3;
  hg.beginPath(); hg.arc(cx, cy, R + 3, 0, 2 * Math.PI); hg.stroke();
  hg.font = "12px -apple-system, system-ui, sans-serif";
  hg.textAlign = "center"; hg.textBaseline = "middle";
  for (let m = 0; m < 8; m++) {
    const a = (2 * Math.PI * m) / 8;
    const px = cx + (R + 3) * Math.cos(a), py = cy - (R + 3) * Math.sin(a);
    hg.fillStyle = "#ffffff"; hg.beginPath(); hg.arc(px, py, 6, 0, 2 * Math.PI); hg.fill();
    hg.strokeStyle = "#1f1d1a"; hg.lineWidth = 2; hg.stroke();
    hg.fillStyle = "#1f1d1a";
    hg.fillText(String(m), cx + (R + 18) * Math.cos(a), cy - (R + 18) * Math.sin(a));
  }
  heatGeom = { scale, cx, cy, h, points: f.points };
  $("heatMin").textContent = `${f.min.toFixed(0)}`;
  $("heatMax").textContent = `${f.max.toFixed(0)} N/m`;
  $("heatInfo").textContent = fieldSummary(f);
}

heat.addEventListener("pointermove", (ev) => {
  if (!heatGeom) return;
  const rect = heat.getBoundingClientRect();
  const s = heat.width / rect.width;
  const x = ((ev.clientX - rect.left) * s - heatGeom.cx) / heatGeom.scale;
  const y = (heatGeom.cy - (ev.clientY - rect.top) * s) / heatGeom.scale;
  let best = null, bd = Infinity;
  for (const p of heatGeom.points) {
    const d = (p[0] - x) ** 2 + (p[1] - y) ** 2;
    if (d < bd) { bd = d; best = p; }
  }
  if (!best || bd > heatGeom.h * heatGeom.h) { $("heatInfo").textContent = fieldSummary(field[lugHead]); return; }
  const r = Math.hypot(best[0], best[1]) / field[lugHead].radius_m;
  const deg = (Math.atan2(best[1], best[0]) * 180 / Math.PI + 360) % 360;
  $("heatInfo").textContent = `r/R ${r.toFixed(2)}, ${deg.toFixed(0)}°: ${best[2].toFixed(1)} N/m`;
});
heat.addEventListener("pointerleave", () => {
  if (field && field[lugHead]) $("heatInfo").textContent = fieldSummary(field[lugHead]);
});

for (const el of document.querySelectorAll('input[name="lugHead"]')) {
  el.addEventListener("change", () => { lugHead = el.value; syncLugs(); drawHeat(); });
}
$("lugOn").addEventListener("change", () => {
  const hs = headSpec();
  if ($("lugOn").checked) hs.lug_tensions_n_per_m = Array(8).fill(hs.tension_n_per_m);
  else delete hs.lug_tensions_n_per_m;
  applyControls();
});
$("lugEven").addEventListener("click", () => {
  const hs = headSpec();
  if (!hs.lug_tensions_n_per_m) return;
  hs.lug_tensions_n_per_m = Array(8).fill(hs.tension_n_per_m);
  hs.tension_n_per_m = lugMean(hs.lug_tensions_n_per_m);
  applyControls();
});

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
  syncLugs();
  scheduleField();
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
    const hs = spec.instrument[id];
    const next = Number($(id).value);
    if (hs.lug_tensions_n_per_m) {
      // 러그가 있으면 8러그를 같은 비로 옮기고 평균을 다시 맞춘다
      const ratio = next / hs.tension_n_per_m;
      hs.lug_tensions_n_per_m = hs.lug_tensions_n_per_m.map((t) => Math.round(t * ratio * 100) / 100);
      hs.tension_n_per_m = lugMean(hs.lug_tensions_n_per_m);
    } else {
      hs.tension_n_per_m = next;
    }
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

buildLugControls();
loadKeymap();
drawPad();
init();
