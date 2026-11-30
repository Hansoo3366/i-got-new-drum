"""G1 새 채점 지표(experiments/log.md "새 채점 지표"). 다른 도구가 불러 쓴다.
직접 실행하면 참조 녹음의 중앙값을 낸다: python3 -I experiments/tools/drum_metrics.py"""
import glob, math, os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import attack_metrics as A

NAMES = ["f_peak", "body_mid", "lf_drop", "hf_drop", "Q1"]
CHANNELS = {"위": 9, "아래": 8, "OHL": 5, "OHR": 6}


def spectrum(s, sr):
    n = 1 << 17
    return np.fft.rfftfreq(n, 1 / sr), np.abs(np.fft.rfft(s, n)) ** 2


def bandpass(x, sr, lo, hi):
    n = 1 << int(math.ceil(math.log2(2 * len(x))))
    X = np.fft.rfft(x, n)
    f = np.fft.rfftfreq(n, 1 / sr)
    X[(f < lo) | (f >= hi)] = 0
    return np.fft.irfft(X, n)[: len(x)]


def measure(x, sr):
    """[f_peak, body_mid, lf_drop, hf_drop, Q1]. 150 ms보다 짧으면 있는 만큼만 쓴다."""
    x = np.asarray(x, float)
    x = x[A.onset(x):]
    k = lambda ms: int(ms * sr / 1e3)
    f, P = spectrum(x[: k(150)], sr)
    m = (f >= 60) & (f <= 800)
    peak = f[m][P[m].argmax()]
    f, P = spectrum(x[: k(100)], sr)
    e = lambda a, b: P[(f >= a) & (f < b)].sum()
    mid = 10 * math.log10(e(125, 250) / e(500, 1000))

    def drop(lo, hi):
        y = bandpass(x[: k(400)], sr, lo, hi)
        z = lambda a, b: (y[k(a): k(b)] ** 2).mean()
        return 10 * math.log10(z(0, 20) / z(80, 100))

    return [peak, mid, drop(100, 500), drop(2000, 10000), np.abs(x[: k(60)]).max() / np.abs(x[: k(3)]).max()]


def peaks(x, sr, lo=60, hi=1000, floor_db=-20, apart=25, count=3):
    """0–150 ms 스펙트럼의 큰 봉우리(진동수 목록, 큰 순)"""
    x = np.asarray(x, float)
    x = x[A.onset(x):][: int(0.15 * sr)]
    f, P = spectrum(x, sr)
    m = (f >= lo) & (f <= hi)
    f, Q = f[m], P[m].copy()
    top, out = Q.max(), []
    while len(out) < count:
        i = Q.argmax()
        if Q[i] < top * 10 ** (floor_db / 10):
            break
        out.append(float(f[i]))
        Q[np.abs(f - f[i]) < apart] = 0
    return out


def recordings():
    out = {c: [] for c in CHANNELS}
    for p in glob.glob(A.REF + "*-Snare.wav"):
        sr, x = A.load(p)
        for c, k in CHANNELS.items():
            out[c].append(measure(x[:, k], sr))
    return {c: np.array(v) for c, v in out.items()}


if __name__ == "__main__":
    print("녹음 29타 중앙값:", NAMES)
    for c, v in recordings().items():
        print(c, np.round(np.median(v, 0), 2))
