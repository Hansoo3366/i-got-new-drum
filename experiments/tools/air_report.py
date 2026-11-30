"""G1 공기(3차원) 판정(experiments/log.md). 실행: python3 -I experiments/tools/air_report.py
입력: target/out/air/*.f64 (96 kHz, cargo run --example g1_air)"""
import math, os
import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
D, SR = ROOT + "/target/out/air/", 96000
CONDS = [(v, r) for v in ("1", "5", "10") for r in ("0", "0.15", "0.3", "0.45", "0.6")]
k = lambda ms: int(round(ms * SR / 1000))


def read(n):
    return np.frombuffer(open(D + n + ".f64", "rb").read(), "<f8")


def cut(n):
    x = read(n)
    return x[int(np.argmax(np.abs(x) > 0.02 * np.abs(x).max())):]


def pk(x, a, b):
    return np.abs(x[k(a):k(b)]).max()


def spec(x, ms):
    s = x[: k(ms)]
    n = 1 << 16
    P = np.abs(np.fft.rfft(s * np.hanning(len(s)), n)) ** 2
    return np.fft.rfftfreq(n, 1 / SR), P


def main():
    med = {}
    print("설정 | 범위 안 /15 | Q1 중앙(범위) | Q6 중앙(범위) | OFF 대비 전체 최대 | 40-60 ms dB | 2-10k % | 최대 시각 ms")
    for n in ("A0", "A1", "A2", "A3"):
        q1, q6, qo, lv, hf, tm = [], [], [], [], [], []
        for v, r in CONDS:
            x, o = cut(f"{n}_on_{v}_{r}_sum"), cut(f"{n}_off_{v}_{r}_sum")
            q1.append(pk(x, 0, 60) / pk(x, 0, 3))
            q6.append(pk(x, 6, 60) / pk(x, 0, 6))
            qo.append(np.abs(x).max() / np.abs(o).max())
            W = [(0, 3), (3, 6), (6, 9), (9, 12), (12, 15), (15, 20), (20, 25), (25, 30), (30, 40), (40, 60)]
            rms = [math.sqrt((x[k(a):k(b)] ** 2).mean()) for a, b in W]
            lv.append(20 * math.log10(rms[-1] / max(rms)))
            f, P = spec(x, 5)
            hf.append(100 * P[(f >= 2e3) & (f < 1e4)].sum() / P[(f >= 60) & (f < 12e3)].sum())
            tm.append(np.abs(x[:k(60)]).argmax() / SR * 1e3)
        ok = sum(a <= 1.87 and b <= 1.05 for a, b in zip(q1, q6))
        med[n] = (np.median(q1), np.median(q6))
        print(f"{n} | {ok:2} {'범위 안' if ok >= 13 else ''} | {np.median(q1):.2f} ({min(q1):.2f}-{max(q1):.2f}) | "
              f"{np.median(q6):.2f} ({min(q6):.2f}-{max(q6):.2f}) | {np.median(qo):.2f} ({min(qo):.2f}-{max(qo):.2f}) | "
              f"{np.median(lv):.1f} | {np.median(hf):.3f} | {np.median(tm):.1f} ({min(tm):.1f}-{max(tm):.1f})")
    d = [1 - med["A3"][i] / med["A0"][i] for i in (0, 1)]
    print(f"A3 대 A0: Q1 {100 * d[0]:+.0f}% 감소, Q6 {100 * d[1]:+.0f}% 감소 → "
          + ("크게 기여" if min(d) >= 0.3 else "등록 기준(둘 다 30%) 미달"))
    for n in ("A0", "A1", "A2", "A3"):
        x = cut(f"{n}_off_5_0.3_sum")
        f, P = spec(x, 100)
        m = (f >= 60) & (f < 12000)
        f, P = f[m], P[m]
        Q, tot, peaks, top = P.copy(), P.sum(), [], 0.0
        for _ in range(5):
            i = Q.argmax()
            sel = (np.abs(f - f[i]) <= 15) & (Q > 0)
            top += P[sel].sum()
            peaks.append(int(round(float(f[i]))))
            Q[np.abs(f - f[i]) <= 25] = 0
        print(f"{n} OFF 5 m/s r0.3: 상위5봉우리 {100 * top / tot:.1f}%, 봉우리 {peaks} Hz(큰 순), "
              f"최대 {np.abs(x).max():.1f} Pa, ON 최대 {np.abs(cut(n + '_on_5_0.3_sum')).max():.1f} Pa")
    for s in ("on", "off"):
        a, b = np.abs(read(f"A3_{s}_5_0.3_sum")).max(), np.abs(read(f"A3wide_{s}_5_0.3_sum")).max()
        print(f"여유 0.12 -> 0.20 m ({s}): {a:.2f} -> {b:.2f} Pa ({100 * (b / a - 1):+.1f}%) {'통과' if abs(b / a - 1) <= 0.05 else '초과'}")


main()
