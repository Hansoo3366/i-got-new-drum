"""G1 1단계(싼 바깥 공기) 판정(experiments/log.md). 실행: python3 -I experiments/tools/cheap_air_report.py"""
import os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import drum_metrics as M

D, SR = M.A.ROOT + "/target/out/cheap_air/", 96000
CONDS = [(v, r) for v in ("1", "5", "10") for r in ("0", "0.15", "0.3", "0.45", "0.6")]
read = lambda n, t, v, r: np.frombuffer(open(f"{D}{n}_{t}_{v}_{r}.f64", "rb").read(), "<f8")


def main():
    print("ON 15조건 중앙값 [최소–최대]:", M.NAMES)
    res = {}
    for n in ("A0", "A2", "B4"):
        for t in ("on", "off"):
            res[n, t] = np.array([M.measure(read(n, t, v, r), SR) for v, r in CONDS])
            m = res[n, t]
            print(f"{n} {t:3}", " | ".join(f"{np.median(m[:, i]):7.2f} [{m[:, i].min():.1f}–{m[:, i].max():.1f}]" for i in range(5)))
    ref = M.recordings()
    print("녹음(위/아래/OHL) 중앙값 범위:")
    for i, name in enumerate(M.NAMES):
        v = [np.median(ref[c][:, i]) for c in ("위", "아래", "OHL")]
        print(f"   {name}: {min(v):.2f}–{max(v):.2f}")
    b = res["B4", "on"]
    ok = (b[:, 1] >= 5) & (b[:, 0] >= 150) & (b[:, 0] <= 250) & (b[:, 2] >= 18)
    med = np.median(b, 0)
    print(f"\n합격선(중앙값): body_mid {med[1]:+.1f} ≥ 5 → {'통과' if med[1] >= 5 else '실패'}, "
          f"f_peak {med[0]:.0f} (150–250) → {'통과' if 150 <= med[0] <= 250 else '실패'}, "
          f"lf_drop {med[2]:.1f} ≥ 18 → {'통과' if med[2] >= 18 else '실패'}; 세 조건을 모두 만족한 조건 {ok.sum()}/15")
    for lab, kw in (("엄격(후보도 큰 순 3개, -20 dB)", {}), ("느슨(후보 12개, -40 dB)", dict(count=12, floor_db=-40))):
        for cand in ("B4", "A0"):
            n = 0
            for v, r in CONDS:
                a, b = M.peaks(read("A2", "off", v, r), SR), M.peaks(read(cand, "off", v, r), SR, **kw)
                n += all(any(abs(q / p - 1) <= 0.10 for q in b) for p in a)
            print(f"V2 {lab}: {cand} {n}/15 {'(대조)' if cand == 'A0' else ''}")


main()
