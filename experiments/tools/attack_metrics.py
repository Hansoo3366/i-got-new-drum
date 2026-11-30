"""G1 분리 출력의 어택 지표(experiments/log.md). 실행: python3 -I experiments/tools/attack_metrics.py
입력: target/out/split/*.f64 (96 kHz, cargo run --example g1_split), reference-data/drskit/*.wav (있으면)"""
import glob, math, os, struct, sys
import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SPLIT, REF = ROOT + "/target/out/split/", ROOT + "/reference-data/drskit/"
EDGES = [0, 1, 2, 5, 10, 20, 50]


def biquad(kind, f, q, sr):
    w = 2 * math.pi * f / sr
    c, s = math.cos(w), math.sin(w)
    a = s / (2 * q)
    b = {"lp": ((1 - c) / 2, 1 - c, (1 - c) / 2), "hp": ((1 + c) / 2, -(1 + c), (1 + c) / 2)}[kind]
    a0 = 1 + a
    return [x / a0 for x in b], [-2 * c / a0, (1 - a) / a0]


def filt(x, sr, kind, f):
    for q in (0.5411961, 1.3065630):  # 4차 Butterworth = biquad 2개
        (b0, b1, b2), (a1, a2) = biquad(kind, f, q, sr)
        y = np.empty(len(x)); x1 = x2 = y1 = y2 = 0.0
        for i, v in enumerate(x):
            o = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2
            x2, x1, y2, y1 = x1, v, y1, o
            y[i] = o
        x = y
    return x


def bandpass(x, sr, lo, hi):
    return filt(filt(x, sr, "hp", lo), sr, "lp", hi)


def onset(x):
    return int(np.argmax(np.abs(x) > 0.02 * np.abs(x).max()))


def metrics(x, sr):
    x = np.asarray(x, float); i = onset(x)
    x = x[i : i + int(0.12 * sr)]
    hi = bandpass(x, sr, 2e3, 1e4)
    full = bandpass(x, sr, 60.0, 12e3 if sr > 30000 else 1e4)
    tot = (full[: int(0.1 * sr)] ** 2).sum()
    k = lambda ms: int(ms * sr / 1000)
    r = {f"{a}-{b}": 10 * math.log10((hi[k(a) : k(b)] ** 2).sum() / tot + 1e-30)
         for a, b in zip(EDGES, EDGES[1:])}
    r["0-5"] = 10 * math.log10((hi[: k(5)] ** 2).sum() / tot + 1e-30)
    env = np.abs(hi)
    w = max(1, k(0.2)); env = np.convolve(env, np.ones(w) / w, "full")[: len(env)]
    r["t50_ms"] = 1000 * int(np.argmax(env >= 0.5 * env[: k(20)].max())) / sr + 1000 * i / sr
    low = bandpass(x, sr, 100.0, 500.0)
    lv = lambda a, b: 10 * math.log10((low[k(a) : k(b)] ** 2).mean() + 1e-30)
    r["decay_dB"] = lv(10, 30) - lv(100, 120)
    return r


def load(p):
    b = open(p, "rb").read(); i = 12
    while i + 8 <= len(b):
        n = struct.unpack("<I", b[i + 4 : i + 8])[0]
        if b[i : i + 4] == b"fmt ": fmt = struct.unpack("<HHIIHH", b[i + 8 : i + 24])
        if b[i : i + 4] == b"data": data = b[i + 8 : i + 8 + n]
        i += 8 + n + (n & 1)
    f, ch, sr, _, _, bits = fmt
    assert f == 3 and bits == 32
    n = len(data) // (4 * ch)
    return sr, np.frombuffer(data[: n * 4 * ch], "<f4").astype(float).reshape(n, ch)


def f64(name):
    return np.frombuffer(open(SPLIT + name + ".f64", "rb").read(), "<f8")


def show(tag, r):
    print(f"{tag:26}", " ".join(f"{k}:{r[k]:6.1f}" for k in ["0-1", "1-2", "2-5", "5-10", "10-20", "20-50"]),
          f"| 0-5 {r['0-5']:6.1f} | t50 {r['t50_ms']:.2f} | decay {r['decay_dB']:.1f}")


def main():
    sr = 96000
    print("## 모델 (dB, 0-100 ms 60-12k 전체 대비)")
    for on in ("on", "off"):
        for v in ("1", "5", "10"):
            for part in ("batter", "resonant", "sum"):
                show(f"{on} {v} {part}", metrics(f64(f"{on}_{v}_{part}"), sr))
    print("\n## S6 질량")
    for m in (17000, 5000, 1000, 200):
        show(f"mass {m / 1000:g} g batter", metrics(f64(f"mass_{m}mg_batter"), sr))
    if not os.path.isdir(REF): return
    files = sorted(glob.glob(REF + "*-Snare.wav"), key=lambda p: int(os.path.basename(p).split("-")[0]))
    chan = {"top": 9, "bottom": 8, "OHL": 5, "OHR": 6}; res = {c: [] for c in chan}
    for p in files:
        s, x = load(p)
        for c, k in chan.items():
            m = metrics(x[:, k], s); m["onset"] = 1000 * onset(x[:, k]) / s; res[c].append(m)
    print("\n## 녹음 중앙값 (n=%d)" % len(files))
    for c in chan:
        med = {k: float(np.median([m[k] for m in res[c]])) for k in res[c][0]}
        show(c, med)
        lo = np.mean([m["0-5"] for m in res[c][:3]]); hi = np.mean([m["0-5"] for m in res[c][-3:]])
        print(f"   S5 여린3 {lo:.1f} → 센3 {hi:.1f} dB ({hi - lo:+.1f})")
    d = [b["t50_ms"] - t["t50_ms"] for b, t in zip(res["bottom"], res["top"])]
    print(f"S3 t50(아래−위) 중앙값 {np.median(d):+.2f} ms (사분위 {np.percentile(d, 25):+.2f} ~ {np.percentile(d, 75):+.2f})")


if __name__ == "__main__":
    main()
