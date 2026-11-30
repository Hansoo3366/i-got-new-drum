"""G1 되살아남 판정(experiments/log.md "되살아남"). 실행: python3 -I experiments/tools/revival_report.py
입력: target/out/revival/*.f64 (96 kHz, cargo run --example g1_revival)"""
import math, os
import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
D, SR = ROOT + "/target/out/revival/", 96000
CONDS = [(v, r) for v in ("1", "5", "10") for r in ("0", "0.15", "0.3", "0.45", "0.6")]
LATE = [(12, 15), (15, 20), (20, 25), (25, 30), (30, 40), (40, 60)]
k = lambda ms: int(round(ms * SR / 1000))


def read(n):
    return np.frombuffer(open(D + n + ".f64", "rb").read(), "<f8")


def onset(x):
    return int(np.argmax(np.abs(x) > 0.02 * np.abs(x).max()))


def revival(x):
    x = x[onset(x):]
    pk = lambda a, b: np.abs(x[k(a):k(b)]).max()
    rms = [20 * math.log10(np.sqrt((x[k(a):k(b)] ** 2).mean()) + 1e-30) for a, b in [(9, 12)] + LATE]
    v1 = pk(12, 40) / pk(0, 12)
    v2 = max(b - a for a, b in zip(rms[1:], rms[2:]))  # 12 ms 뒤의 창끼리
    t = np.abs(x[k(12):k(40)]).argmax() / SR * 1e3 + 12
    S = np.abs(np.fft.rfft(x[: k(5)] * np.hanning(k(5)), 1 << 15)) ** 2
    f = np.fft.rfftfreq(1 << 15, 1 / SR)
    hf = 100 * S[(f >= 2e3) & (f < 1e4)].sum() / S[(f >= 60) & (f < 12e3)].sum()
    return v1, v2, t, hf



def ok(v):
    return v[0] <= 0.88 and v[1] <= 3.0


def burst(w):
    """와이어 힘의 0.25 ms 평균이 12–40 ms(온셋 = 첫 힘)에서 최대인 시각 [스텝]"""
    first = int(np.argmax(w > 0))
    env = np.convolve(w, np.ones(24) / 24, "same")
    a, b = first + k(12), first + k(40)
    return a + int(env[a:b].argmax()), first


def main():
    print("설정 | 되살아남 없음 /15 | V1 중앙(범위) | V2 중앙(최대) dB | 2-10k % 중앙")
    names = ["off", "base", "s60", "s180", "s540", "hf1e-3", "hf1e-2", "ei5e-5", "ei1.4e-4", "chi0.1", "chi1",
             "T2.5", "T6", "T7", "T8", "T9", "T10", "T12", "T14", "T16", "T20", "mu1.5", "mu6"]
    for n in names:
        rs = [revival(read(f"{n}_{v}_{r}_sum")) for v, r in CONDS if os.path.exists(f"{D}{n}_{v}_{r}_sum.f64")]
        v1, v2 = [r[0] for r in rs], [r[1] for r in rs]
        g = sum(map(ok, rs))
        print(f"{n:9}| {g:2}/{len(rs)} {'없앰' if g >= 13 else ''} | {np.median(v1):.2f} ({min(v1):.2f}-{max(v1):.2f}) | "
              f"{np.median(v2):+.1f} ({max(v2):+.1f}) | {np.median([r[3] for r in rs]):.3f}")
    print("\n와이어 충돌의 크기(같은 조건 OFF의 최대 음압 대비, 15조건 중앙값; 등록하지 않은 측정)")
    win = [(0, 3), (3, 6), (6, 9), (9, 12), (12, 15), (15, 20), (20, 25), (25, 30), (30, 40), (40, 60)]
    print("설정 | 전체 최대 | 최대 시각 ms | 창별 " + " ".join(f"{a}-{b}" for a, b in win))
    for n in names:
        ms, ts, ws = [], [], []
        for v, r in CONDS:
            x, o = read(f"{n}_{v}_{r}_sum"), np.abs(read(f"off_{v}_{r}_sum")).max()
            x = np.abs(x[onset(x):])
            ms.append(x.max() / o); ts.append(x[:k(60)].argmax() / SR * 1e3)
            ws.append([x[k(a):k(b)].max() / o for a, b in win])
        print(f"{n:9}| {np.median(ms):5.2f} | {np.median(ts):5.1f} ({min(ts):.1f}-{max(ts):.1f}) | "
              + " ".join(f"{q:5.2f}" for q in np.median(ws, 0)))
    print("\nR1 진단(기준 15조건)")
    ca = cb = cc = 0
    for v, r in CONDS:
        x, w = read(f"base_{v}_{r}_sum"), read(f"base_{v}_{r}_wire")
        s = read(f"base_{v}_{r}_strand").reshape(-1, 20)
        e = read(f"base_{v}_{r}_energy")
        o = onset(x)
        env = np.convolve(w, np.ones(24) / 24, "same")
        i0 = int(np.argmax(w > 0))
        a = i0 + k(12); b = i0 + k(30)
        ib = a + int(env[a:b].argmax())
        xp = o + k(12) + int(np.abs(x[o + k(12):o + k(40)]).argmax())
        # 막에서 1 m까지의 지연(약 3.3 ms)은 두 시각 모두에 있는 음파 지연이 아니므로 음압 시각에서 뺀다
        lag = (xp - ib) / SR * 1e3 - 1.14 / 343 * 1e3
        j = s[ib - k(0.5):ib + k(0.5)].sum(0)
        neff = j.sum() ** 2 / (j ** 2).sum()
        before, after = e[ib - k(3):ib].max(), e[ib:ib + k(3)].min()
        drop = 1 - after / before
        ca += abs(lag) <= 2; cb += neff >= 15; cc += drop >= 0.5
        print(f"{v:>3} r{r:<4}: 충돌 {(ib - i0) / SR * 1e3:5.1f} ms(첫 접촉 뒤), 음압-충돌 {lag:+5.1f} ms, 유효 줄 {neff:4.1f}/20, "
              f"와이어 에너지 {before:.4f}->{after:.4f} J (-{100 * drop:.0f}%)")
    print(f"(a) {ca}/15, (b) {cb}/15, (c) {cc}/15  (지지선 10)")
    print("\nP1 비행 가설")
    pts = []
    for n, T, mu in (("T2.5", 2.5, 3), ("base", 5, 3), ("T10", 10, 3), ("T20", 20, 3), ("mu1.5", 5, 1.5), ("mu6", 5, 6)):
        ts = []
        for v, r in CONDS:
            ib, i0 = burst(read(f"{n}_{v}_{r}_wire"))
            ts.append((ib - i0) / SR * 1e3)
        per = 2 * 0.33 * math.sqrt(mu * 1e-3 / T) * 1e3
        pts.append((per, float(np.median(ts))))
        print(f"{n:6} 주기 {per:5.1f} ms, 충돌 시각 중앙 {np.median(ts):5.1f} ms (범위 {min(ts):.1f}-{max(ts):.1f})")
    X, Y = np.log([p[0] for p in pts]), np.log([p[1] for p in pts])
    slope, c = np.polyfit(X, Y, 1)
    r2 = 1 - ((Y - slope * X - c) ** 2).sum() / ((Y - Y.mean()) ** 2).sum()
    print(f"기울기 {slope:.2f}, R2 {r2:.2f}")


main()
