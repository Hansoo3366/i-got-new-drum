"""줄무늬 지표 R(experiments/log.md "4단계"): 2–10 kHz 엔벨로프의 6–25 ms 자기상관 최댓값(20–120 ms).
직접 실행하면 판별력 확인: 녹음 / 녹음의 감쇠를 준 백색 잡음 / base."""
import glob, os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import drum_metrics as M


def stripes(x, sr):
    x = np.asarray(x, float)
    x = x[M.A.onset(x):][: int(0.13 * sr)]
    y = M.bandpass(x, sr, 2000, 10000)
    w = int(0.001 * sr)
    e = np.convolve(y * y, np.ones(w) / w, mode="same")
    e = 10 * np.log10(e[int(0.02 * sr): int(0.12 * sr)] + e.max() * 1e-9)
    t = np.arange(len(e))
    e = e - np.polyval(np.polyfit(t, e, 1), t)
    a = np.correlate(e, e, mode="full")[len(e) - 1:]
    a = a / a[0]
    return float(a[int(0.006 * sr): int(0.025 * sr)].max())


if __name__ == "__main__":
    print("R 중앙값 [10%, 90%]")
    for c, k in M.CHANNELS.items():
        r = []
        for p in sorted(glob.glob(M.A.REF + "*-Snare.wav")):
            sr, x = M.A.load(p)
            r.append(stripes(x[:, k], sr))
        print(f"  녹음 {c}: {np.median(r):.2f} [{np.percentile(r, 10):.2f}, {np.percentile(r, 90):.2f}]")
    sr, d = M.A.load(M.A.REF + "16-Snare.wav")
    rng = np.random.default_rng(7)
    r = []
    for _ in range(50):
        n = int(0.4 * 48000)
        z = rng.standard_normal(n) * 10 ** (-np.interp(np.arange(n) / 48, [0, 24, 118, 200, 285, 600], [0, 10, 20, 30, 40, 77]) / 20)
        r.append(stripes(z, 48000))
    print(f"  백색 잡음(녹음의 감쇠): {np.median(r):.2f} [{np.percentile(r, 10):.2f}, {np.percentile(r, 90):.2f}]")
    D = M.A.ROOT + "/target/out/stage2/"
    v = [stripes(np.frombuffer(open(f"{D}base_{a}_{b}.f64", "rb").read(), "<f8"), 96000) for a in ("1", "5", "10") for b in ("0", "0.15", "0.3", "0.45", "0.6")]
    print(f"  base(C8) 15조건: {np.median(v):.2f} [{min(v):.2f}, {max(v):.2f}]")
