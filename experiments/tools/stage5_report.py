"""G1 5단계 표(experiments/log.md "5단계"). 실행: python3 -I experiments/tools/stage5_report.py
입력: target/out/stage5/*.f64 (g1_stage5), stage4의 L1W0E1D1과 L0W0E0D0, cheap_air의 C8_off"""
import os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import stage2_report as T
import stage3_report as S3
from stripes import stripes

M, SR = T.M, T.SR
OUT = M.A.ROOT + "/target/out/"


def tail(x):
    """200–400 ms, 2 kHz 위 최대 봉우리 (Hz, ±150 Hz 점유 %)"""
    s = x[M.A.onset(x):][int(0.2 * SR): int(0.4 * SR)]
    P = np.abs(np.fft.rfft(s * np.hanning(len(s)), 1 << 17)) ** 2
    f = np.fft.rfftfreq(1 << 17, 1 / SR)
    i = np.where(f > 2000)[0][P[f > 2000].argmax()]
    return f[i], 100 * P[np.abs(f - f[i]) < 150].sum() / P[f > 60].sum()


def late(x):
    """100–180 ms의 2–4k, 4–8k 레벨(같은 대역 0–20 ms 대비 dB)"""
    x = x[M.A.onset(x):][: int(0.19 * SR)]
    out = []
    for a, b in ((2000, 4000), (4000, 8000)):
        y = M.bandpass(x, SR, a, b) ** 2
        out.append(10 * np.log10(y[int(0.1 * SR): int(0.18 * SR)].mean() / y[: int(0.02 * SR)].mean()))
    return out


def main():
    print("설정 | f_peak body_mid lf_drop hf_drop Q1 | (가) | (나) | V5 | 통과 | R | 2-4k/4-8k 100-180 ms | 125-250 250-500 | 늦은 봉우리 Hz(중앙), 점유 최대 %")
    for n, d in (("L0W0E0D0", "stage4/"), ("L1W0E1D1", "stage4/"), ("N0", "stage5/"), ("N1", "stage5/"), ("N2", "stage5/"), ("N3", "stage5/")):
        T.D = OUT + d
        s = T.score(n)
        if s is None:
            print(n, "없음(발산 등)")
            continue
        X = [T.read(n, v, r) for v, r in T.CONDS]
        v, t = T.verdict(s), [tail(x) for x in X]
        L, b = np.median([late(x) for x in X], 0), np.median([S3.bands(x, SR) for x in X], 0)
        print(f"{n:8s} | " + " ".join(f"{q:6.2f}" for q in s["med"]) + f" | {s['diff']:5.1f} | {s['rise']:+5.1f} | {s['v5']}/15 | " + "".join("O" if q else "X" for q in v) + (" 통과" if all(v) else "") +
              f" | {np.median([stripes(x, SR) for x in X]):.2f} | {L[0]:5.1f} {L[1]:5.1f} | {b[0]:5.1f} {b[1]:5.1f} | {np.median([q[0] for q in t]):.0f}, {max(q[1] for q in t):.1f}")
    import glob
    for c, k in M.CHANNELS.items():
        q = []
        for p in glob.glob(M.A.REF + "*-Snare.wav"):
            sr, x = M.A.load(p)
            y = x[:, k][M.A.onset(x[:, k]):][: int(0.19 * sr)]
            z = [10 * np.log10((M.bandpass(y, sr, a, b) ** 2)[int(0.1 * sr): int(0.18 * sr)].mean() / (M.bandpass(y, sr, a, b) ** 2)[: int(0.02 * sr)].mean()) for a, b in ((2000, 4000), (4000, 8000))]
            q.append(z + S3.bands(x[:, k], sr)[:2])
        print("녹음", c, "2-4k/4-8k 100-180 ms, 125-250, 250-500:", np.round(np.median(q, 0), 1))


if __name__ == "__main__":
    main()
