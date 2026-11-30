"""G1 1단계 C 판정(experiments/log.md). 실행: python3 -I experiments/tools/cheap_air_c_report.py
입력: target/out/cheap_air/*.f64 (g1_cheap_air, g1_cheap_air c)"""
import os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import drum_metrics as M

D, SR = M.A.ROOT + "/target/out/cheap_air/", 96000
CONDS = [(v, r) for v in ("1", "5", "10") for r in ("0", "0.15", "0.3", "0.45", "0.6")]
read = lambda n, t, v, r: np.frombuffer(open(f"{D}{n}_{t}_{v}_{r}.f64", "rb").read(), "<f8")


def tail_tone(x):
    """200–400 ms, 2 kHz 위 최대 봉우리와 ±150 Hz의 점유(60 Hz 이상 대비)"""
    x = x[M.A.onset(x):]
    s = x[int(0.2 * SR): int(0.4 * SR)]
    P = np.abs(np.fft.rfft(s * np.hanning(len(s)), 1 << 17)) ** 2
    f = np.fft.rfftfreq(1 << 17, 1 / SR)
    i = np.where(f > 2000)[0][P[f > 2000].argmax()]
    return float(f[i]), 100 * P[np.abs(f - f[i]) < 150].sum() / P[f > 60].sum()


def main():
    print("V5 종소리(ON 15조건): 최대 점유 % (중앙값), 10% 이하인 조건 수")
    for n in ("A0", "B4", "C4", "C6", "C8"):
        t = [tail_tone(read(n, "longon", v, r)) for v, r in CONDS]
        share = np.array([q[1] for q in t])
        print(f"  {n}: 최대 {share.max():.1f}%, 중앙값 {np.median(share):.1f}%, ≤10%: {(share <= 10).sum()}/15, 봉우리(최대 조건) {t[int(share.argmax())][0]:.0f} Hz")
    print("V2 OFF 봉우리(엄격):")
    ref = [M.peaks(read("A2", "off", v, r), SR) for v, r in CONDS]
    for n in ("C4", "C6", "C8", "B4", "A0"):
        got = sum(all(any(abs(q / p - 1) <= 0.10 for q in M.peaks(read(n, "off", v, r), SR)) for p in a)
                  for a, (v, r) in zip(ref, CONDS))
        print(f"  {n}: {got}/15 {'통과' if got >= 13 else '실패'}")
    print("ON 15조건 중앙값:", M.NAMES)
    a2 = np.median(np.array([M.measure(read("A2", "on", v, r), SR) for v, r in CONDS]), 0)
    print("  A2 ", np.round(a2, 2))
    for n in ("C4", "C6", "C8"):
        m = np.array([M.measure(read(n, "longon", v, r)[: int(0.16 * SR)], SR) for v, r in CONDS])
        med = np.median(m, 0)
        ok = sum((m[:, 1] >= 5) & (m[:, 0] >= 150) & (m[:, 0] <= 250) & (m[:, 2] >= 18))
        print(f"  {n} {np.round(med, 2)} | 범위 " + " ".join(f"{m[:, i].min():.1f}–{m[:, i].max():.1f}" for i in range(5)))
        print(f"      합격선: body_mid {'통과' if med[1] >= 5 else '실패'}, f_peak {'통과' if 150 <= med[0] <= 250 else '실패'}, "
              f"lf_drop {'통과' if med[2] >= 18 else '실패'}; 셋 다 만족 {ok}/15 | M1(A2와): f_peak {100 * (med[0] / a2[0] - 1):+.1f}%, "
              f"body_mid {med[1] - a2[1]:+.1f} dB, lf_drop {med[2] - a2[2]:+.1f} dB")


main()
