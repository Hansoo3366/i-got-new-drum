"""G1 6단계 판정(experiments/log.md "6단계"). 실행: python3 -I experiments/tools/stage6_report.py
입력: target/out/stage6/*.f64 (g1_stage6)"""
import glob, os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import stage3_report as S3
from stripes import stripes

M, T, SR = S3.M, S3.T, 96000
D = M.A.ROOT + "/target/out/stage6/"
NAMES = M.NAMES + ["125-250", "250-500", "500-1k", "1-2k", "2-4k", "4-8k"]


def read(n, c, v, r):
    return np.frombuffer(open(f"{D}{n}_{v}_{r}_{c}.f64", "rb").read(), "<f8")


def vector(x, sr):
    """등록한 11개 값. 5개 지표는 앞 0.16 s에서 잰다(1–5단계와 같음)."""
    x = np.asarray(x, float)
    return np.array(M.measure(x[: int(0.16 * sr)] if sr == SR else x, sr) + S3.bands(x, sr))


def main():
    rec = {c: [] for c in ("위", "아래")}
    for p in sorted(glob.glob(M.A.REF + "*-Snare.wav")):
        sr, x = M.A.load(p)
        for c, k in (("위", 9), ("아래", 8)):
            rec[c].append(vector(x[:, k], sr))
    lo = {c: np.percentile(v, 10, axis=0) for c, v in rec.items()}
    hi = {c: np.percentile(v, 90, axis=0) for c, v in rec.items()}
    print("값:", NAMES)
    for c in rec:
        print(f"녹음 {c}: 중앙", np.round(np.median(rec[c], 0), 1))
        print("        10%", np.round(lo[c], 1), "\n        90%", np.round(hi[c], 1))
    signals = [(f"{n} {lab}", n, ch, tgt) for n in ("P1", "P0") for lab, ch, tgt in
               (("윗마이크", "m0", "위"), ("아랫마이크", "m1", "아래"), ("Dry", "dry", "위"), ("Dry", "dry", "아래"),
                ("윗 0.03", "m2", "위"), ("윗 0.07", "m3", "위"), ("윗 0.4R", "m4", "위"),
                ("아래 0.03", "m5", "아래"), ("아래 0.07", "m6", "아래"), ("아래 0.4R", "m7", "아래"))]
    for lab, n, ch, tgt in signals:
        X = [read(n, ch, v, r) for v, r in T.CONDS]
        V = np.array([vector(x, SR) for x in X])
        med = np.median(V, 0)
        ok = (med >= lo[tgt]) & (med <= hi[tgt])
        hf = np.median(V[:, 3].reshape(3, 5), 1)
        print(f"{lab:10s} 대 녹음 {tgt}: {ok.sum():2d}/11 | " + " ".join(f"{q:6.1f}{'' if o else '*'}" for q, o in zip(med, ok)) +
              f" | hf_drop 1/5/10 {np.round(hf, 1)} | R {np.median([stripes(x, SR) for x in X]):.2f}")
    print("* = 녹음 10–90% 밖")


if __name__ == "__main__":
    main()
