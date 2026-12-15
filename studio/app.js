// ignd 패드 (G1.5 + G3 + G4). 빌드 도구 없는 순수 JS.
// 서버 API: /api/default, /api/render, /api/preview-cache, /api/tension-field, /api/room-presets.
"use strict";

const $ = (id) => document.getElementById(id);
const pad = $("pad");
const g = pad.getContext("2d");

let spec = null;          // 지금 악기 설정(SnareSpec)
let audio = null;         // AudioContext는 첫 사용자 입력에서 만든다
let cache = null;         // { center: { soft, mid, hard }, edge: {...} } → { dry, mix, tracks }(AudioBuffer)
let renderCtl = null;     // 패드 렌더 AbortController
let previewCtl = null;    // 프리뷰 AbortController
let previewTimer = 0;
let lastHit = null;       // 패드에 표시할 마지막 타격 [x, y]
const held = new Set();   // 누르고 있는 키(event.code)

const SPEEDS = { soft: 1, mid: 5, hard: 10 };
// center는 키맵의 동작 이름이고 자리는 안쪽 0.3R이다(서버의 PREVIEW_POSITIONS와 같아야 한다).
const POSITIONS = { center: [0, 0.3], edge: [0, 0.8] };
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
  const what = `r/R ${Math.hypot(...position).toFixed(2)}, ${speed} m/s`;
  const t0 = performance.now();
  const ctl = renderCtl;
  const tick = () => { if (renderCtl === ctl) setStatus(`렌더 중… ${((performance.now() - t0) / 1000).toFixed(1)} s 경과 (${what})`); };
  tick();
  const timer = setInterval(tick, 100);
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
    const [heard, buffer] = await keepTake(body);
    play(buffer);
    setStatus(`렌더 ${(body.elapsed_ms / 1000).toFixed(2)} s (${s.render.quality}${body.preset ? ", 프리셋 " + body.preset.name : ""}), 듣기: ${heard}`);
    showDiagnosis(body);
  } catch (e) {
    if (e.name !== "AbortError") setStatus(String(e), true);
  } finally {
    clearInterval(timer);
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

// 명세가 바뀌면 이전 캐시는 바로 버린다(새 캐시가 올 때까지 키 연주는 패드처럼 렌더한다).
function schedulePreview() {
  clearTimeout(previewTimer);
  cache = null;
  previewTimer = setTimeout(refreshPreview, 150);
}

async function refreshPreview() {
  if (previewCtl) previewCtl.abort();
  cache = null;
  const ctl = new AbortController();
  previewCtl = ctl;
  const preset = Boolean(spec.render.preset);
  const what = preset ? "연구용 프리셋 production 6타" : "6타";
  const t0 = performance.now();
  const tick = () => {
    if (previewCtl === ctl) {
      $("preview").textContent = `프리뷰 캐시: ${what} 계산 중… ${((performance.now() - t0) / 1000).toFixed(1)} s 경과. 그동안 키 연주는 패드처럼 렌더합니다.`;
    }
  };
  tick();
  const timer = setInterval(tick, 100);
  try {
    const res = await fetch("/api/preview-cache", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ spec, unhinged: $("unhinged").checked }),
      signal: ctl.signal,
    });
    const body = await res.json();
    if (res.status === 409 || previewCtl !== ctl) return;
    clearInterval(timer);
    if (!res.ok) { $("preview").textContent = "프리뷰 캐시 실패: " + body.error; return; }
    const next = { center: {}, edge: {} };
    const errors = [];
    for (const hit of body.hits) {
      if (hit.error) { errors.push(`${hit.position}/${hit.strength}: ${hit.error}`); continue; }
      next[hit.position][hit.strength] = await decodeTake(hit);
    }
    // 디코드하는 동안 명세가 바뀌었으면 버린다
    if (previewCtl !== ctl) return;
    cache = next;
    $("preview").textContent = `프리뷰 캐시: 6타 ${(body.elapsed_ms / 1000).toFixed(2)} s (${body.quality}, 스레드 ${body.workers}개). ${body.notice}` +
      (errors.length ? ` 실패: ${errors.join("; ")}` : "");
  } catch (e) {
    if (e.name !== "AbortError" && previewCtl === ctl) $("preview").textContent = "프리뷰 캐시 실패: " + e;
  } finally {
    clearInterval(timer);
  }
}

// ---------- 키맵 (keymap.json) ----------

const KEY_ACTIONS = {
  center: "안쪽 치기 (중심에서 30%)",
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
  part(keysOf("center"), "안쪽(30%)");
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
    const take = cache && cache[pos][strength];
    lastHit = POSITIONS[pos]; drawPad();
    if (take) {
      const [heard, buffer] = pickFrom(take);
      play(buffer);
      setStatus(`프리뷰 ${pos === "center" ? "안쪽" : "가장자리"} ${strength === "soft" ? "약" : strength === "hard" ? "강" : "중"}, 듣기: ${heard}`);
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

// ---------- 공간·마이크 (G4) ----------
// 평면도(위에서 본 x–y, y 위쪽). 명세의 room·microphones·mix·instrument.position_m을 직접 고친다.

const roomCanvas = $("room");
const rg = roomCanvas.getContext("2d");
let roomPresets = null;   // /api/room-presets
let savedRoom = null;     // 끈 동안 보관한 방 설정(다시 켜면 되살림)
let selectedMic = 0;
let drag = null;          // { kind: "snare" } | { kind: "mic", index }
let roomGeom = null;      // { scale, ox, oy }
let lastTake = null;      // 마지막 패드 렌더: { dry, mix, tracks: { id: AudioBuffer }, recording }
let listen = "dry";       // 지금 듣는 트랙: "dry" | "mix" | 마이크 id
let listenWant = "dry";   // 사용자가 고른 트랙(방을 잠시 꺼도 기억했다가 되살린다)
const MIC_MARGIN = 0.05;  // 마이크를 벽에서 띄우는 거리 [m](서버 검사 0.01보다 넉넉히)
const PATTERNS = { omni: "무지향(omni)", cardioid: "카디오이드", figure8: "8자(figure8)" };

const round3 = (v) => Math.round(v * 1000) / 1000;
const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

function presetInfo(name) {
  return roomPresets ? roomPresets.presets.find((p) => p.name === name) : null;
}

function roomDims() {
  const r = spec.room;
  if (r.dimensions_m) return r.dimensions_m;
  const p = presetInfo(r.preset);
  return p ? p.dimensions_m : null;
}

function roomReady() {
  return Boolean(spec.room && roomDims() && spec.instrument.position_m && spec.microphones);
}

const drumR = () => spec.instrument.diameter_m / 2;
const batterC = () => spec.instrument.position_m;
function resonantC() {
  const p = spec.instrument.position_m;
  return [p[0], p[1], p[2] - spec.instrument.depth_m];
}
const attached = (m) => m.id === "top" || m.id === "bottom";

// 마이크 축이 막 중심을 겨누게 한다(bottom은 아랫막).
function aim(m) {
  const t = m.id === "bottom" ? resonantC() : batterC();
  const d = [0, 1, 2].map((k) => t[k] - m.position_m[k]);
  const n = Math.hypot(...d);
  if (n > 1e-6) m.direction = d.map((v) => round3(v / n));
}

function defaultRoom() {
  const p = presetInfo("recording_studio");
  const dims = p ? [...p.dimensions_m] : [8, 6, 3.5];
  const c = [round3(dims[0] * 0.45), round3(dims[1] * 0.5), 0.65];
  const R = drumR(), D = spec.instrument.depth_m;
  const at = (deg) => [round3(c[0] + 0.7 * R * Math.cos(deg * Math.PI / 180)), round3(c[1] + 0.7 * R * Math.sin(deg * Math.PI / 180))];
  const [tx, ty] = at(35), [bx, by] = at(-35);
  return {
    room: { preset: "recording_studio", dimensions_m: dims },
    microphones: [
      { id: "top", position_m: [tx, ty, round3(c[2] + 0.06)], direction: [0, 0, -1], pattern: "cardioid" },
      { id: "bottom", position_m: [bx, by, round3(c[2] - D - 0.06)], direction: [0, 0, 1], pattern: "cardioid", invert_polarity: true },
      { id: "room", position_m: [round3(c[0] + 2.0), round3(c[1] + 1.3), 1.6], direction: [-1, 0, 0], pattern: "omni" },
    ],
    mix: { top: 0, bottom: -3, room: -6 },
    position_m: c,
  };
}

// 스네어를 방 안에, 마이크를 벽에서 띄워 넣는다. top·bottom은 스네어를 따라간다.
function placeSnare(x, y, z) {
  const dims = roomDims();
  const R = drumR(), D = spec.instrument.depth_m, m = 0.02;
  const c = spec.instrument.position_m;
  const next = [
    round3(clamp(x, R + m, dims[0] - R - m)),
    round3(clamp(y, R + m, dims[1] - R - m)),
    round3(clamp(z, D + m, dims[2] - m)),
  ];
  const delta = next.map((v, k) => v - c[k]);
  spec.instrument.position_m = next;
  for (const mic of spec.microphones) {
    if (attached(mic)) mic.position_m = mic.position_m.map((v, k) => v + delta[k]);
  }
  fitMics();
}

function fitMics() {
  const dims = roomDims();
  for (const mic of spec.microphones) {
    mic.position_m = mic.position_m.map((v, k) => round3(clamp(v, MIC_MARGIN, dims[k] - MIC_MARGIN)));
    aim(mic);
  }
}

function roomOn() {
  const s = savedRoom || defaultRoom();
  spec.room = s.room;
  spec.microphones = s.microphones;
  spec.mix = s.mix;
  spec.instrument.position_m = s.position_m;
  const c = spec.instrument.position_m;
  placeSnare(c[0], c[1], c[2]);
}

function roomOff() {
  if (spec.room) {
    savedRoom = { room: spec.room, microphones: spec.microphones, mix: spec.mix, position_m: spec.instrument.position_m };
  }
  delete spec.room; delete spec.microphones; delete spec.mix; delete spec.instrument.position_m;
}

// 방 편집은 프리뷰 캐시(Dry 전용)와 장력장에 영향이 없다: 명세 글과 그림만 갱신한다.
function roomChanged() {
  $("specText").value = JSON.stringify(spec, null, 2);
  drawRoom();
  syncMicTable();
  // 프리뷰 캐시에 마이크 트랙이 들어 있으므로 방·마이크가 바뀌어도 다시 만든다
  schedulePreview();
}

function roomSummary() {
  const r = spec.room;
  const dims = roomDims();
  const p = r.preset ? presetInfo(r.preset) : null;
  const take = lastTake && lastTake.recording;
  let text = `${dims.map((v) => v.toFixed(1)).join(" × ")} m`;
  if (take) {
    const eyr = take.eyring_rt60_s, sab = take.sabine_rt60_s;
    text += `. 마지막 렌더의 방: Sabine ${sab.toFixed(2)} s, Eyring ${eyr.toFixed(2)} s, 반사 차수 ${take.max_order}`;
    const peaks = take.tracks.map((t) => `${t.id} ${t.peak_pa.toFixed(1)} Pa`).join(", ");
    text += `. 트랙 피크: ${peaks}${take.mix ? `, mix ${take.mix.peak_pa.toFixed(1)} Pa` : ""}`;
  } else if (p) {
    text += `. 프리셋 기본 치수에서 Sabine ${p.sabine_rt60_s.toFixed(2)} s, Eyring ${p.eyring_rt60_s.toFixed(2)} s, 반사 차수 ${p.max_order}`;
  }
  return text + ".";
}

function micGain(pattern, c) {
  if (pattern === "cardioid") return 0.5 * (1 + c);
  if (pattern === "figure8") return c;
  return 1;
}

function drawPolar(mic, px, py, color) {
  const n = Math.hypot(...mic.direction) || 1;
  const a = mic.direction.map((v) => v / n);
  const Rp = 26;
  for (const sign of [1, -1]) {
    rg.beginPath();
    let any = false;
    for (let k = 0; k <= 96; k++) {
      const phi = (2 * Math.PI * k) / 96;
      const gval = sign * micGain(mic.pattern, a[0] * Math.cos(phi) + a[1] * Math.sin(phi));
      const r = Rp * Math.max(0, gval);
      if (gval > 1e-3) any = true;
      const x = px + r * Math.cos(phi), y = py - r * Math.sin(phi);
      if (k === 0) rg.moveTo(x, y); else rg.lineTo(x, y);
    }
    if (!any) continue;
    rg.setLineDash(sign > 0 ? [] : [3, 3]);
    rg.strokeStyle = color; rg.lineWidth = 1.5; rg.stroke();
  }
  rg.setLineDash([]);
  // 축(수평 투영)
  rg.beginPath(); rg.moveTo(px, py); rg.lineTo(px + Rp * a[0], py - Rp * a[1]);
  rg.strokeStyle = color; rg.lineWidth = 2; rg.stroke();
}

function drawPaths(mic, P) {
  const [X, Y] = roomDims();
  const s = batterC(), m = mic.position_m;
  const images = [[-s[0], s[1]], [2 * X - s[0], s[1]], [s[0], -s[1]], [s[0], 2 * Y - s[1]]];
  const walls = [[0, 0], [0, X], [1, 0], [1, Y]];
  rg.strokeStyle = "rgba(95, 102, 112, 0.7)"; rg.lineWidth = 1; rg.setLineDash([4, 3]);
  images.forEach((im, i) => {
    const [axis, at] = walls[i];
    const t = (at - im[axis]) / (m[axis] - im[axis]);
    const hit = [im[0] + t * (m[0] - im[0]), im[1] + t * (m[1] - im[1])];
    rg.beginPath(); rg.moveTo(...P(s[0], s[1])); rg.lineTo(...P(hit[0], hit[1])); rg.lineTo(...P(m[0], m[1])); rg.stroke();
  });
  rg.setLineDash([]);
  rg.strokeStyle = "rgba(31, 29, 26, 0.55)"; rg.lineWidth = 1;
  rg.beginPath(); rg.moveTo(...P(s[0], s[1])); rg.lineTo(...P(m[0], m[1])); rg.stroke();
}

function drawRoom() {
  const w = roomCanvas.width, h = roomCanvas.height, pad = 22;
  rg.clearRect(0, 0, w, h);
  roomGeom = null;
  if (!spec || !spec.room) return;
  if (!roomReady()) {
    rg.fillStyle = "#5f6670"; rg.font = "13px -apple-system, system-ui, sans-serif";
    rg.fillText("명세의 방 설정이 완전하지 않습니다(서버가 검사합니다)", 12, 24);
    return;
  }
  const [X, Y] = roomDims();
  const scale = Math.min((w - 2 * pad) / X, (h - 2 * pad) / Y);
  const ox = (w - X * scale) / 2, oy = (h + Y * scale) / 2;
  roomGeom = { scale, ox, oy };
  const P = (x, y) => [ox + x * scale, oy - y * scale];
  rg.fillStyle = "#f4f6f8"; rg.fillRect(ox, oy - Y * scale, X * scale, Y * scale);
  // 격자(1 m, 큰 방은 5 m)
  const step = Math.max(X, Y) > 30 ? 5 : 1;
  rg.strokeStyle = "rgba(31, 29, 26, 0.07)"; rg.lineWidth = 1;
  for (let x = step; x < X; x += step) { rg.beginPath(); rg.moveTo(...P(x, 0)); rg.lineTo(...P(x, Y)); rg.stroke(); }
  for (let y = step; y < Y; y += step) { rg.beginPath(); rg.moveTo(...P(0, y)); rg.lineTo(...P(X, y)); rg.stroke(); }
  rg.strokeStyle = "#5f6670"; rg.lineWidth = 3; rg.strokeRect(ox, oy - Y * scale, X * scale, Y * scale);
  rg.fillStyle = "#5f6670"; rg.font = "11px -apple-system, system-ui, sans-serif";
  rg.textAlign = "left"; rg.textBaseline = "alphabetic";
  rg.fillText(`격자 ${step} m`, ox + 4, oy - 4);
  const sel = spec.microphones[selectedMic];
  if ($("roomPaths").checked && sel) drawPaths(sel, P);
  // 스네어(와이어는 x 방향)
  const c = batterC();
  const [cx, cy] = P(c[0], c[1]);
  const rpx = Math.max(drumR() * scale, 6);
  rg.fillStyle = "#e3e7eb"; rg.beginPath(); rg.arc(cx, cy, rpx, 0, 2 * Math.PI); rg.fill();
  rg.strokeStyle = drag && drag.kind === "snare" ? "#b4441f" : "#8a8378"; rg.lineWidth = 2; rg.stroke();
  rg.strokeStyle = "rgba(60, 55, 50, 0.4)"; rg.lineWidth = 1;
  rg.beginPath(); rg.moveTo(cx - 0.8 * rpx, cy); rg.lineTo(cx + 0.8 * rpx, cy); rg.stroke();
  // 마이크
  spec.microphones.forEach((mic, i) => {
    const [mx, my] = P(mic.position_m[0], mic.position_m[1]);
    const color = i === selectedMic ? "#b4441f" : "rgba(31, 29, 26, 0.75)";
    drawPolar(mic, mx, my, color);
    rg.fillStyle = color; rg.beginPath(); rg.arc(mx, my, 4.5, 0, 2 * Math.PI); rg.fill();
    rg.strokeStyle = "#ffffff"; rg.lineWidth = 1.5; rg.stroke();
    // 라벨은 스네어 중심에서 먼 쪽에 둔다(top·bottom이 겹치지 않게)
    let ux = mx - cx, uy = my - cy;
    const un = Math.hypot(ux, uy);
    if (un < 1) { ux = 1; uy = 0; } else { ux /= un; uy /= un; }
    rg.fillStyle = "#1f1d1a"; rg.font = "12px -apple-system, system-ui, sans-serif";
    rg.textAlign = ux >= 0 ? "left" : "right"; rg.textBaseline = "middle";
    rg.fillText(mic.id, mx + 14 * ux, my + 14 * uy);
  });
}

function roomPoint(ev) {
  const rect = roomCanvas.getBoundingClientRect();
  const s = roomCanvas.width / rect.width;
  const px = (ev.clientX - rect.left) * s, py = (ev.clientY - rect.top) * s;
  return { px, py, x: (px - roomGeom.ox) / roomGeom.scale, y: (roomGeom.oy - py) / roomGeom.scale };
}

roomCanvas.addEventListener("pointerdown", (ev) => {
  if (!roomGeom || !roomReady()) return;
  const p = roomPoint(ev);
  const toPx = (q) => Math.hypot(roomGeom.ox + q[0] * roomGeom.scale - p.px, roomGeom.oy - q[1] * roomGeom.scale - p.py);
  let best = -1, bd = 9;
  spec.microphones.forEach((m, i) => {
    const d = toPx(m.position_m) - (i === selectedMic ? 1 : 0);
    if (d < bd) { bd = d; best = i; }
  });
  if (best >= 0) {
    drag = { kind: "mic", index: best };
    selectedMic = best;
  } else if (toPx(batterC()) <= Math.max(drumR() * roomGeom.scale, 8)) {
    drag = { kind: "snare" };
  } else {
    return;
  }
  roomCanvas.setPointerCapture(ev.pointerId);
  drawRoom(); syncMicTable();
});

roomCanvas.addEventListener("pointermove", (ev) => {
  if (!drag || !roomGeom) return;
  const p = roomPoint(ev);
  if (drag.kind === "snare") {
    placeSnare(p.x, p.y, batterC()[2]);
  } else {
    const mic = spec.microphones[drag.index];
    mic.position_m = [p.x, p.y, mic.position_m[2]];
    fitMics();
  }
  cache = null; // 끄는 동안 명세가 바뀐다. 놓으면(endDrag) 새로 만든다
  drawRoom();
});

function endDrag() {
  if (!drag) return;
  drag = null;
  roomChanged();
}
roomCanvas.addEventListener("pointerup", endDrag);
roomCanvas.addEventListener("pointercancel", endDrag);

function syncMicTable() {
  const tbody = $("micTable").tBodies[0];
  if (!spec.room || !spec.microphones) { tbody.replaceChildren(); return; }
  // 입력 중인 칸은 다시 만들지 않는다
  if (tbody.contains(document.activeElement) && tbody.rows.length === spec.microphones.length) {
    [...tbody.rows].forEach((tr, i) => tr.classList.toggle("selected", i === selectedMic));
    return;
  }
  const rows = spec.microphones.map((mic, i) => {
    const tr = document.createElement("tr");
    tr.classList.toggle("selected", i === selectedMic);
    const name = document.createElement("td");
    name.textContent = mic.id;
    const pat = document.createElement("select");
    pat.name = `pattern-${mic.id}`;
    pat.setAttribute("aria-label", `${mic.id} 지향성`);
    for (const [v, label] of Object.entries(PATTERNS)) pat.append(new Option(label, v, false, v === mic.pattern));
    pat.addEventListener("change", () => { mic.pattern = pat.value; selectedMic = i; roomChanged(); });
    const z = document.createElement("input");
    z.type = "number"; z.step = "0.01"; z.value = mic.position_m[2]; z.name = `height-${mic.id}`;
    z.setAttribute("aria-label", `${mic.id} 높이 [m]`);
    z.addEventListener("change", () => {
      const v = Number(z.value);
      if (!Number.isFinite(v)) return;
      mic.position_m[2] = v; fitMics(); selectedMic = i;
      z.blur(); roomChanged();
    });
    const db = document.createElement("input");
    db.type = "number"; db.step = "1"; db.min = "-60"; db.max = "24";
    db.placeholder = "빠짐"; db.name = `mix-${mic.id}`;
    db.value = spec.mix && mic.id in spec.mix ? spec.mix[mic.id] : "";
    db.setAttribute("aria-label", `${mic.id} 믹스 이득 [dB], 비우면 믹스에서 뺌`);
    db.addEventListener("change", () => {
      spec.mix = spec.mix || {};
      if (db.value === "") delete spec.mix[mic.id];
      else spec.mix[mic.id] = Number(db.value);
      if (!Object.keys(spec.mix).length) delete spec.mix;
      db.blur(); roomChanged(); syncTrackPick();
    });
    const inv = document.createElement("input");
    inv.type = "checkbox"; inv.name = `invert-${mic.id}`; inv.checked = Boolean(mic.invert_polarity);
    inv.setAttribute("aria-label", `${mic.id} 위상 반전`);
    inv.addEventListener("change", () => {
      if (inv.checked) mic.invert_polarity = true; else delete mic.invert_polarity;
      selectedMic = i; roomChanged();
    });
    const cells = [name, pat, z, db, inv].map((el) => {
      if (el.tagName === "TD") return el;
      const td = document.createElement("td"); td.append(el); return td;
    });
    tr.append(...cells);
    tr.addEventListener("pointerdown", () => { if (selectedMic !== i) { selectedMic = i; drawRoom(); [...tbody.rows].forEach((r, k) => r.classList.toggle("selected", k === i)); } });
    return tr;
  });
  tbody.replaceChildren(...rows);
  $("roomInfo").textContent = roomSummary();
}

function trackChoices() {
  const out = [["dry", "Dry (축상 1 m)"]];
  if (spec.room && spec.mix) out.push(["mix", "Mix"]);
  if (spec.room && spec.microphones) for (const m of spec.microphones) out.push([m.id, m.id]);
  return out;
}

function syncTrackPick() {
  const box = $("trackPick");
  const choices = trackChoices();
  listen = choices.some(([v]) => v === listenWant) ? listenWant : "dry";
  const legend = document.createElement("legend");
  legend.textContent = "듣기 (패드 렌더와 다시 듣기)";
  const labels = choices.map(([v, text]) => {
    const label = document.createElement("label");
    const r = document.createElement("input");
    r.type = "radio"; r.name = "track"; r.value = v; r.checked = v === listen;
    r.addEventListener("change", () => { listen = listenWant = v; replay(); });
    label.append(r, " ", text);
    return label;
  });
  box.replaceChildren(legend, ...labels);
}

// 듣기 선택(listen)에 맞는 [이름, AudioBuffer]. 없으면 Dry.
function pickFrom(take) {
  if (listen === "mix" && take.mix) return ["mix", take.mix];
  if (take.tracks[listen]) return [listen, take.tracks[listen]];
  return ["dry", take.dry];
}

function pickTrack() {
  return lastTake ? pickFrom(lastTake) : null;
}

function replay() {
  const t = pickTrack();
  if (!t) { setStatus("아직 렌더한 소리가 없습니다. 패드를 클릭하세요"); return; }
  play(t[1]);
  setStatus(`듣기: ${t[0]}${t[0] !== listen ? ` (${listen} 트랙이 마지막 렌더에 없어 Dry)` : ""}`);
}

// 렌더 응답(또는 프리뷰 한 타)의 Dry·믹스·마이크 트랙을 디코드한다.
async function decodeTake(body) {
  const rec = body.recording;
  const ids = rec ? rec.tracks.map((t) => t.id) : [];
  const buffers = await Promise.all([
    decode(body.wav_base64),
    rec && rec.mix ? decode(rec.mix.wav_base64) : null,
    ...(rec ? rec.tracks.map((t) => decode(t.wav_base64)) : []),
  ]);
  const tracks = {};
  ids.forEach((id, i) => { tracks[id] = buffers[2 + i]; });
  return { dry: buffers[0], mix: buffers[1], tracks, recording: rec };
}

async function keepTake(body) {
  lastTake = await decodeTake(body);
  if (spec.room) $("roomInfo").textContent = roomSummary();
  return pickTrack();
}

function syncRoomPanel() {
  const on = Boolean(spec.room);
  $("roomOn").checked = on;
  $("roomPanel").hidden = !on;
  syncTrackPick();
  if (!on) return;
  const sel = $("roomPreset");
  const names = roomPresets ? roomPresets.presets.map((p) => p.name) : [];
  const opts = names.map((n) => new Option(n, n));
  if (!spec.room.preset) opts.unshift(new Option("(명세의 면 설정)", ""));
  sel.replaceChildren(...opts);
  sel.value = spec.room.preset || "";
  const dims = roomDims();
  ["roomX", "roomY", "roomZ"].forEach((id, k) => { $(id).value = dims ? dims[k] : ""; });
  if (spec.microphones && selectedMic >= spec.microphones.length) selectedMic = 0;
  syncMicTable();
  drawRoom();
  $("roomInfo").textContent = roomReady() ? roomSummary() : "명세의 방 설정이 완전하지 않습니다";
}

$("roomPreset").addEventListener("change", () => {
  const p = presetInfo($("roomPreset").value);
  if (!p || !roomReady()) return;
  const old = roomDims();
  const frac = (q) => [q[0] / old[0], q[1] / old[1]];
  // 스네어와 떨어진 마이크는 방 안의 상대 위치를 지킨다
  const loose = spec.microphones.filter((m) => !attached(m)).map((m) => [m, frac(m.position_m)]);
  const fs = frac(batterC());
  spec.room = { preset: p.name, dimensions_m: [...p.dimensions_m] };
  for (const [m, f] of loose) { m.position_m[0] = f[0] * p.dimensions_m[0]; m.position_m[1] = f[1] * p.dimensions_m[1]; }
  placeSnare(fs[0] * p.dimensions_m[0], fs[1] * p.dimensions_m[1], batterC()[2]);
  lastTake = lastTake && { ...lastTake, recording: null };
  syncRoomPanel();
  roomChanged();
});

["roomX", "roomY", "roomZ"].forEach((id, k) => {
  $(id).addEventListener("change", () => {
    const v = Number($(id).value);
    if (!Number.isFinite(v) || !roomReady()) return;
    spec.room.dimensions_m = [...roomDims()];
    spec.room.dimensions_m[k] = v;
    const c = batterC();
    placeSnare(c[0], c[1], c[2]);
    roomChanged();
  });
});

// 화면이 프리셋 전용인 동안 방 패널(#roomSection)은 숨겨져 있어 이 스위치는 눌리지 않는다.
$("roomOn").addEventListener("change", () => {
  if ($("roomOn").checked) roomOn(); else roomOff();
  applyControls();
});
$("roomPaths").addEventListener("change", drawRoom);
$("replay").addEventListener("click", () => { ctx(); replay(); });

async function loadRoomPresets() {
  try {
    const res = await fetch("/api/room-presets");
    roomPresets = await res.json();
  } catch (e) {
    roomPresets = null;
  }
}

// ---------- 설정 ----------

function syncControls() {
  const i = spec.instrument;
  $("batter").value = i.batter.tension_n_per_m;
  $("resonant").value = i.resonant.tension_n_per_m;
  // 표시는 항상 명세의 실제 값(슬라이더 범위를 벗어나도)
  $("batterOut").textContent = i.batter.tension_n_per_m;
  $("resonantOut").textContent = i.resonant.tension_n_per_m;
  $("strainer").checked = i.strainer.engaged;
  $("unhinged").checked = spec.mode === "unhinged";
  $("specText").value = JSON.stringify(spec, null, 2);
  syncLugs();
  syncRoomPanel();
  scheduleField();
  drawPad();
}

// 이 화면은 연구용 프리셋 전용이다. 프리셋은 head_damping, 방, 마이크, 믹스를 받지 않으므로 뺀다.
// 뺀 항목의 이름을 돌려준다.
function usePreset(s) {
  const dropped = [];
  if (s.instrument.head_damping !== undefined) { delete s.instrument.head_damping; dropped.push("head_damping"); }
  if (s.instrument.position_m !== undefined) { delete s.instrument.position_m; dropped.push("position_m"); }
  for (const k of ["room", "microphones", "mix"]) {
    if (s[k] !== undefined) { delete s[k]; dropped.push(k); }
  }
  s.render.preset = "research_close_mic";
  s.render.quality = "production";
  return dropped;
}

// 체크박스·KeyS용. 장력은 읽지 않는다: 슬라이더 범위(1500–6000) 밖의 값(불러온 명세, --unhinged)을
// 슬라이더가 자른 값으로 덮어쓰면 안 되기 때문이다. 장력은 슬라이더를 움직였을 때만 바뀐다.
function applyControls() {
  const i = spec.instrument;
  i.strainer.engaged = $("strainer").checked;
  // 스트레이너는 처음부터 이 상태(전환 이벤트는 패드에서 쓰지 않음)
  spec.performance = spec.performance.filter((e) => e.type === "strike");
  usePreset(spec);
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
for (const id of ["strainer", "unhinged"]) {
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
    const dropped = usePreset(s);
    spec = s;
    syncControls();
    schedulePreview();
    setStatus("명세를 불러왔습니다. 검증은 서버가 합니다" +
      (dropped.length ? `. 이 화면은 연구용 프리셋 전용이라 ${dropped.join(", ")}을(를) 뺐습니다` : ""));
  } catch (e) {
    setStatus("불러오기 실패: " + e.message, true);
  }
});

async function init() {
  try {
    await loadRoomPresets();
    spec = await (await fetch("/api/default")).json();
    usePreset(spec);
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
