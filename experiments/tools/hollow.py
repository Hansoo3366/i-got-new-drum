"""'텅 빈 소리'의 사후 참고 측정: 0–100 ms 스펙트럼(60–8000 Hz)에서 가장 큰 봉우리 5개(±15 Hz)가 차지하는 에너지 몫과,
에너지의 90%를 담는 데 필요한 1/24 옥타브 칸의 수(작을수록 몇 개의 음에 몰림). 합격선 없음."""
import glob, os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import drum_metrics as M


def hollow(x, sr):
    x = np.asarray(x, float)
    x = x[M.A.onset(x):][: int(0.1 * sr)]
    f, P = M.spectrum(x, sr)
    m = (f >= 60) & (f <= 8000)
    f, P = f[m], P[m].copy()
    total, top, Q = P.sum(), 0.0, P.copy()
    for _ in range(5):
        i = Q.argmax()
        near = np.abs(f - f[i]) <= 15
        top += Q[near].sum()
        Q[near] = 0
    edges = 60 * 2 ** (np.arange(0, 24 * np.log2(8000 / 60) + 1) / 24)
    bins = np.sort(np.histogram(f, edges, weights=P)[0])[::-1]
    return 100 * top / total, int(np.searchsorted(np.cumsum(bins), 0.9 * total) + 1)


def main():
    rec = [hollow(M.A.load(p)[1][:, 9], M.A.load(p)[0]) for p in sorted(glob.glob(M.A.REF + "*-Snare.wav"))]
    print("DRSKit 위 29타: 상위 5봉우리 %", np.round(np.percentile([r[0] for r in rec], [10, 50, 90]), 1), "| 90% 칸 수", np.percentile([r[1] for r in rec], [10, 50, 90]))
    import struct
    for p in sorted(glob.glob(M.A.ROOT + "/reference-data/avl/wav/38-*-3.wav")):
        b = open(p, "rb").read()
        x = np.frombuffer(b[b.index(b"data") + 8:], "<i2") / 32767.0
        print(os.path.basename(p), np.round(hollow(x, 44100), 1))
    f = lambda p: np.frombuffer(open(M.A.ROOT + "/target/out/" + p, "rb").read(), "<f8")
    for n in ("S", "Sc"):
        v = [hollow(f(f"ablate/{n}_{c}_m0.f64") - f(f"ablate/{n}_{c}_m1.f64"), 96000) for c in ("1_0.3", "10_0.3", "5_0.6")]
        print(n, "믹스(세 조건):", [tuple(np.round(q, 1)) for q in v])


if __name__ == "__main__":
    main()
