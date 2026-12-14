"""방향 전환 P4: 같은 타격 세 조건의 청취 비교 파일과 렌더 시간·지표.

조건
  1 old    : 9cd5f52 스튜디오 기본 명세(legacy 막 손실) Dry
  2 new    : 새 스튜디오 기본 명세(문헌 막 손실, 방·마이크) mix
  3 preset : 1과 같은 악기 + research_close_mic(production)

세 신호를 각자 피크가 같은 크기(-6 dBFS)가 되게 맞추고(비교 파일에만 하는 정규화), 피크 위치를
조각 시작 뒤 0.1 s에 맞춰 1.2 s 조각으로 잇는다.

실행: python3 -I experiments/tools/pivot_ab.py <ignd> <old.json> <new.json> <작업 디렉터리> <출력 wav>
"""
import json
import statistics
import subprocess
import sys
import time
import wave

import numpy as np

FS = 48_000


def read24(path):
    with wave.open(path, "rb") as w:
        assert w.getsampwidth() == 3 and w.getframerate() == FS and w.getnchannels() == 1
        raw = np.frombuffer(w.readframes(w.getnframes()), dtype=np.uint8).reshape(-1, 3)
    v = raw[:, 0].astype(np.int32) | (raw[:, 1].astype(np.int32) << 8) | (raw[:, 2].astype(np.int32) << 16)
    v = np.where(v >= 1 << 23, v - (1 << 24), v)
    return v.astype(np.float64) / 8_388_607.0


def write24(path, x):
    q = np.clip(np.round(x * 8_388_607.0), -8_388_608, 8_388_607).astype(np.int32)
    b = np.empty((len(q), 3), dtype=np.uint8)
    b[:, 0] = q & 0xFF
    b[:, 1] = (q >> 8) & 0xFF
    b[:, 2] = (q >> 16) & 0xFF
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(3)
        w.setframerate(FS)
        w.writeframes(b.tobytes())


def render(ignd, spec, out, runs):
    times = []
    for _ in range(runs):
        t0 = time.perf_counter()
        r = subprocess.run([ignd, "render", spec, "-o", out], capture_output=True, text=True)
        times.append(time.perf_counter() - t0)
        if r.returncode:
            raise SystemExit(f"{spec}: {r.stderr}")
    return statistics.median(times), times


def diagnose(ignd, wav):
    r = subprocess.run([ignd, "diagnose", wav], capture_output=True, text=True, check=True)
    return json.loads(r.stdout)


def main():
    ignd, old, new, work, out = sys.argv[1:6]
    with open(old) as f:
        preset = json.load(f)
    preset["render"]["preset"] = "research_close_mic"
    preset["render"]["quality"] = "production"
    preset_path = f"{work}/pivot_preset.json"
    with open(preset_path, "w") as f:
        json.dump(preset, f)
    conds = [
        ("1 old Dry", old, f"{work}/pivot_old.wav", f"{work}/pivot_old.wav", 3),
        ("2 new mix", new, f"{work}/pivot_new.wav", f"{work}/pivot_new.mix.wav", 3),
        ("3 research_close_mic", preset_path, f"{work}/pivot_preset.wav", f"{work}/pivot_preset.wav", 1),
    ]
    seg, lead = int(1.2 * FS), int(0.1 * FS)
    parts, report = [], []
    for name, spec, out_wav, listen, runs in conds:
        median, times = render(ignd, spec, out_wav, runs)
        x = read24(listen)
        d = diagnose(ignd, listen)
        k = int(np.argmax(np.abs(x)))
        y = np.zeros(seg)
        src = x[max(0, k - lead):]
        start = lead - min(k, lead)
        n = min(len(src), seg - start)
        y[start:start + n] = src[:n]
        y *= 0.5 / np.max(np.abs(y))
        parts.append(y)
        keys = ["f01_hz", "spectral_centroid_hz", "attack_rise_ms", "crest_factor", "body_mid_db",
                "band_2k_10k_db", "lf_drop_db", "hf_drop_db", "envelope_roughness"]
        report.append({"condition": name, "file": listen, "render_s_median": median,
                       "render_s_runs": times, "metrics": {k2: d.get(k2) for k2 in keys}})
    write24(out, np.concatenate(parts))
    with open(out.replace(".wav", ".json"), "w") as f:
        json.dump(report, f, indent=1, ensure_ascii=False)
    for r in report:
        print(r["condition"], f"{r['render_s_median']:.2f} s", json.dumps(r["metrics"], ensure_ascii=False))


if __name__ == "__main__":
    main()
