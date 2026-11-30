"""와이어 초기 상태 결과(experiments/log.md). 실행: python3 -I experiments/tools/wire_init_report.py"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import attack_metrics as A

A.SPLIT = A.ROOT + "/target/out/wire_init/"
D, S, T = ["0", "0.2", "0.5", "1"], ["0", "30", "100"], ["0", "0.2"]
M = {}
for v in ("1", "5", "10"):
    for d in D:
        for s in S:
            for t in T:
                n = f"v{v}_d{d}_s{s}_t{t}"
                if os.path.exists(A.SPLIT + n + "_resonant.f64"):
                    M[v, d, s, t] = A.metrics(A.f64(n + "_resonant"), 96000)
print("d mm | s µm | τ | 아랫막 0-5 (1 / 5 / 10 m/s) | 5-10 / 10-20 / 20-50 (5 m/s) | t50 | 세기 1→10 | 윗막 0-5")
w1 = {}
for d in D:
    for s in S:
        for t in T:
            a, b, c = (M[v, d, s, t] for v in ("1", "5", "10"))
            bt = A.metrics(A.f64(f"v5_d{d}_s{s}_t{t}_batter"), 96000)
            w1[d, s, t] = b["0-5"] >= -29.2
            w2 = all(abs(b[k] - r) <= 6 for k, r in (("5-10", -26.8), ("10-20", -17.7), ("20-50", -14.3)))
            print(f"{d:>4} | {s:>3} | {t:>3} | {a['0-5']:.1f} / {b['0-5']:.1f} / {c['0-5']:.1f} | "
                  f"{b['5-10']:.1f} / {b['10-20']:.1f} / {b['20-50']:.1f} | {b['t50_ms']:.1f} | {c['0-5'] - a['0-5']:+.1f} | {bt['0-5']:.1f}"
                  f" | W1 {'통과' if w1[d, s, t] else '-'} W2 {'통과' if w2 else '-'}")
print("\n녹음 아래: 0-5 -26.2 | 5-10 -26.8 / 10-20 -17.7 / 20-50 -14.3 | t50 12.2 | 여린→센 +6.1")


def neighbors(d, s, t):
    i, j, k = D.index(d), S.index(s), T.index(t)
    for a, b, c in ((i + 1, j, k), (i - 1, j, k), (i, j + 1, k), (i, j - 1, k), (i, j, k + 1), (i, j, k - 1)):
        if 0 <= a < 4 and 0 <= b < 3 and 0 <= c < 2:
            yield D[a], S[b], T[c]


ok = [c for c in w1 if w1[c] and any(w1[n] for n in neighbors(*c))]
print("W1 통과(이웃 포함):", len(ok), "조합", ok[:12])
