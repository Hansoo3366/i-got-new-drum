"""G1 2단계 판정(experiments/log.md "2단계"). 실행: python3 -I experiments/tools/stage2_report.py
입력: target/out/stage2/*.f64 (g1_stage2)"""
import os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import drum_metrics as M

D, SR = M.A.ROOT + "/target/out/stage2/", 96000
SPEEDS, RHOS = ("1", "5", "10"), ("0", "0.15", "0.3", "0.45", "0.6")
CONDS = [(v, r) for v in SPEEDS for r in RHOS]
SPREAD = ["s10", "s20", "s30", "s50", "s70", "s100"]
SAG = ["g20", "g40", "g80", "g160", "g320"]
BASE_MID = 4.37


def read(n, v, r):
    p = f"{D}{n}_{v}_{r}.f64"
    return np.frombuffer(open(p, "rb").read(), "<f8") if os.path.exists(p) else None


def tail_share(x):
    """V5: 200–400 ms, 2 kHz 위 최대 봉우리 ±150 Hz의 점유 %(60 Hz 이상 대비)"""
    s = x[M.A.onset(x):][int(0.2 * SR): int(0.4 * SR)]
    P = np.abs(np.fft.rfft(s * np.hanning(len(s)), 1 << 17)) ** 2
    f = np.fft.rfftfreq(1 << 17, 1 / SR)
    i = np.where(f > 2000)[0][P[f > 2000].argmax()]
    return 100 * P[np.abs(f - f[i]) < 150].sum() / P[f > 60].sum()


def levels(x):
    """2–10 kHz 평균제곱(dB): 0–20 ms, 80–100 ms"""
    x = x[M.A.onset(x):][: int(0.16 * SR)]
    y = M.bandpass(x, SR, 2000, 10000)
    k = lambda ms: int(ms * SR / 1e3)
    return [10 * np.log10((y[k(a): k(b)] ** 2).mean()) for a, b in ((0, 20), (80, 100))]


def score(n):
    X = [read(n, v, r) for v, r in CONDS]
    if any(x is None for x in X):
        return None
    m = np.array([M.measure(x[: int(0.16 * SR)], SR) for x in X])
    d = m[:, 2] - m[:, 3]
    hf = m[:, 3].reshape(3, 5)
    v5 = sum(tail_share(x) <= 10 for x in X)
    med = np.median(m, 0)
    L = np.array([levels(x) for x in X])
    return dict(med=med, diff=np.median(d), hfv=np.median(hf, 1), rise=np.median(hf[2]) - np.median(hf[0]), v5=v5, L=L, n8=int((d >= 8).sum()),
                diffv=np.median(d.reshape(3, 5), 1))


def verdict(s):
    return [s["diff"] >= 8, s["rise"] >= 4, s["med"][4] <= 1.9, s["v5"] == 15, s["med"][1] >= BASE_MID - 1.0]


def main():
    base = score("base")
    res = {n: score(n) for n in ["base"] + SPREAD + SAG}
    print("설정 | f_peak body_mid lf_drop hf_drop Q1 | (가)lf-hf 1/5/10 | hf_drop 1/5/10 | (나)차 | V5 | 조건중 lf-hf≥8 | 2-10k 0-20/80-100 (base 대비 dB) | 통과 가나다라마")
    for n, s in res.items():
        if s is None:
            print(f"{n}: 없음(발산 또는 평형 실패) -> 실패")
            continue
        v = verdict(s)
        dl = np.median(s["L"] - base["L"], 0)
        print(f"{n:5s} | " + " ".join(f"{q:6.2f}" for q in s["med"]) + f" | {s['diff']:5.1f} [" + " ".join(f"{q:5.1f}" for q in s["diffv"]) +
              "] | " + " ".join(f"{q:5.1f}" for q in s["hfv"]) + f" | {s['rise']:+5.1f} | {s['v5']}/15 | {s['n8']}/15 | {dl[0]:+5.1f} {dl[1]:+5.1f} | " +
              "".join("O" if q else "X" for q in v) + (" 통과" if all(v) else ""))
    print("음성 대조(base)는 다섯 가지에서 떨어짐:", not all(verdict(base)))
    for fam in (SPREAD, SAG):
        ok = [res[n] is not None and all(verdict(res[n])) for n in fam]
        run = any(all(ok[i: i + 3]) for i in range(len(ok) - 2))
        print(fam, ok, "이웃 3개 연속 통과:", run)
    best = max((n for n in SPREAD + SAG if res[n]), key=lambda n: (sum(verdict(res[n])), res[n]["diff"]))
    print("청취용(규칙): ", best, sum(verdict(res[best])), "/5")


if __name__ == "__main__":
    main()
