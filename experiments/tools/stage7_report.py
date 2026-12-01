"""G1 7단계 나 판정(experiments/log.md "7단계 나"). 실행: python3 -I experiments/tools/stage7_report.py
입력: target/out/stage7/Q1_*.f64 (g1_stage7), 비교로 stage6의 P1"""
import glob, os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import stage6_report as R
from stripes import stripes

M, T, SR, OUT = R.M, R.T, R.SR, R.M.A.ROOT + "/target/out/"


def main():
    rec = {c: [] for c in ("위", "아래")}
    for p in sorted(glob.glob(M.A.REF + "*-Snare.wav")):
        sr, x = M.A.load(p)
        for c, k in (("위", 9), ("아래", 8)):
            rec[c].append(R.vector(x[:, k], sr))
    lo = {c: np.percentile(v, 10, axis=0) for c, v in rec.items()}
    hi = {c: np.percentile(v, 90, axis=0) for c, v in rec.items()}
    print("s =", open(OUT + "stage7/scale.txt").read(), "| 값:", R.NAMES)
    for c in rec:
        print(f"녹음 {c} 중앙", np.round(np.median(rec[c], 0), 1))
    for n, d in (("P1", "stage6/"), ("Q1", "stage7/")):
        R.D = OUT + d
        for lab, ch, tgt in (("윗마이크", "m0", "위"), ("아랫마이크", "m1", "아래"), ("Dry", "dry", "위"), ("Dry", "dry", "아래"), ("윗 0.03", "m2", "위"), ("윗 0.07", "m3", "위"),
                             ("윗 0.4R", "m4", "위"), ("아래 0.03", "m5", "아래"), ("아래 0.07", "m6", "아래"), ("아래 0.4R", "m7", "아래")):
            X = [R.read(n, ch, v, r) for v, r in T.CONDS]
            V = np.array([R.vector(x, SR) for x in X])
            med = np.median(V, 0)
            ok = (med >= lo[tgt]) & (med <= hi[tgt])
            print(f"{n} {lab:7s} 대 {tgt}: {ok.sum():2d}/11 (f_peak 빼고 {ok[1:].sum()}/10) | " + " ".join(f"{q:6.1f}{'' if o else '*'}" for q, o in zip(med, ok)) +
                  f" | hf_drop 1/5/10 {np.round(np.median(V[:, 3].reshape(3, 5), 1), 1)} | R {np.median([stripes(x, SR) for x in X]):.2f}")
    print("* = 녹음 10–90% 밖")


if __name__ == "__main__":
    main()
