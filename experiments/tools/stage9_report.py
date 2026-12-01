"""G1 9단계 표(experiments/log.md "9단계", 합격선 없음). 실행: python3 -I experiments/tools/stage9_report.py
입력: target/out/stage9/*.f64 (g1_stage9)"""
import glob, os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import decay as DC
import stage2_report as T
import stage6_report as R

M, D = DC.M, DC.M.A.ROOT + "/target/out/stage9/"
CONDS = ("1_0.3", "10_0.3", "5_0.6")


def mix(n, c):
    f = lambda ch: np.frombuffer(open(f"{D}{n}_{c}_{ch}.f64", "rb").read(), "<f8")
    return f("m0"), f("m1")


def main():
    files = sorted(glob.glob(M.A.REF + "*-Snare.wav"))
    order = np.argsort([np.abs(M.A.load(p)[1][:, 9]).max() for p in files])
    rec = [R.vector(M.A.load(p)[1][:, 9], M.A.load(p)[0]) for p in files]
    lo, hi = np.percentile(rec, 10, axis=0), np.percentile(rec, 90, axis=0)
    for nm, idx in (("녹음 위 여린10", order[:10]), ("녹음 위 센10", order[19:])):
        d = np.median([DC.decay(M.A.load(files[i])[1][:, 9], M.A.load(files[i])[0]) for i in idx], 0)
        print(f"{nm}: 500-1k 50/100 ms {d[2][0]:.1f}/{d[2][1]:.1f} | 1-2k {d[3][0]:.1f}/{d[3][1]:.1f} | 250-500 {d[1][0]:.1f}/{d[1][1]:.1f}")
    for n in ("G0", "G1", "Gm", "Gfm", "Gfp"):
        X = [mix(n, c) for c in CONDS]
        if any(len(a) == 0 for a, _ in X):
            print(n, "없음(발산 등)")
            continue
        d = [np.median([DC.decay(g, 96000) for g in q], 0) for q in ([a for a, _ in X], [a - b for a, b in X])]
        V = np.array([R.vector(a, 96000) for a, _ in X])
        ok = (np.median(V, 0) >= lo) & (np.median(V, 0) <= hi)
        v5 = max(T.tail_share(a - b) for a, b in X)
        for lab, q in (("윗", d[0]), ("믹스", d[1])):
            print(f"{n:4s} {lab}: 500-1k {q[2][0]:.1f}/{q[2][1]:.1f} | 1-2k {q[3][0]:.1f}/{q[3][1]:.1f} | 250-500 {q[1][0]:.1f}/{q[1][1]:.1f}", end=" | " if lab == "윗" else "\n")
        print(f"      f_peak {[round(float(v[0]), 1) for v in V]} Hz, 11개 중 {int(ok.sum())}, V5 최대 {v5:.1f}%")


if __name__ == "__main__":
    main()
