"""정리 2: 실제 드럼 네 대의 중간 배음 감쇠와 모델 S·Sci(experiments/log.md "정리 2").
실행: python3 -I experiments/tools/real_drums.py. 입력: reference-data/drskit, reference-data/avl/wav(afconvert로 바꾼 것), target/out/ablate"""
import glob, os, struct, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import decay as DC

M = DC.M
ROOT = M.A.ROOT + "/"
KEYS = [("500-1k", 50), ("500-1k", 100), ("1-2k", 50), ("1-2k", 100)]


def rd(p):
    b = open(p, "rb").read()
    i, sr = 12, 0
    while i + 8 <= len(b):
        n = struct.unpack("<I", b[i + 4: i + 8])[0]
        if b[i: i + 4] == b"fmt ":
            sr = struct.unpack("<I", b[i + 12: i + 16])[0]
        if b[i: i + 4] == b"data":
            return sr, np.frombuffer(b[i + 8: i + 8 + n - n % 2], "<i2") / 32767.0
        i += 8 + n + n % 2


def four(x, sr):
    d = DC.decay(x, sr)
    return [d[2][0], d[2][1], d[3][0], d[3][1]]


def clipped(x):
    """연속 3표본 이상이 최대값인 곳의 수"""
    f = np.abs(x) >= 0.9999
    return int((f[2:] & f[1:-1] & f[:-2]).sum())


def main():
    rows, clip = {}, {}
    v = []
    for p in sorted(glob.glob(M.A.REF + "*-Snare.wav")):
        sr, x = M.A.load(p)
        v.append(four(x[:, 9], sr))
    rows["DRSKit 위"] = np.array(v)
    for n in ("PearlSnare", "PearlSnare2", "PorkpieSnare"):
        for lab, pre in ((n, f"38-{n}-"), (n + " 가장자리", f"40-{n}Edge-")):
            v, c = [], []
            for p in sorted(glob.glob(ROOT + f"reference-data/avl/wav/{pre}[1-5].wav")):
                sr, x = rd(p)
                v.append(four(x, sr))
                c.append(clipped(x))
            rows[lab], clip[lab] = np.array(v), c
    print("값(dB, 0–20 ms 대비):", KEYS)
    for n, v in rows.items():
        print(f"{n:22s} 중앙", np.round(np.median(v, 0), 1), "범위", [f"{a:.1f}..{b:.1f}" for a, b in zip(v.min(0), v.max(0))], "| 클리핑 표본", clip.get(n, "-"))
    drums = ["DRSKit 위", "PearlSnare", "PearlSnare2", "PorkpieSnare"]
    med = {n: np.median(rows[n], 0) for n in drums}
    lo, hi = np.min(list(med.values()), 0), np.max(list(med.values()), 0)
    print("드럼 네 대 중앙값의 최소..최대:", [f"{a:.1f}..{b:.1f}" for a, b in zip(lo, hi)])
    sub = {n: np.median(rows[n][[i for i, c in enumerate(clip.get(n, [0] * len(rows[n]))) if c == 0]], 0) if n != "DRSKit 위" else med[n] for n in drums
           if n == "DRSKit 위" or any(c == 0 for c in clip[n])}
    print("클리핑 없는 타격만(참고):", {n: np.round(q, 1).tolist() for n, q in sub.items()})
    f = lambda p: np.frombuffer(open(ROOT + "target/out/" + p, "rb").read(), "<f8")
    for n in ("S", "Sci"):
        for lab, g in (("윗", lambda c: f(f"ablate/{n}_{c}_m0.f64")), ("믹스", lambda c: f(f"ablate/{n}_{c}_m0.f64") - f(f"ablate/{n}_{c}_m1.f64"))):
            V = np.array([four(g(c), 96000) for c in ("1_0.3", "10_0.3", "5_0.6")])
            q = np.median(V, 0)
            ok = (q >= lo) & (q <= hi)
            print(f"{n} {lab}: 중앙 {np.round(q, 1)} 조건별 {np.round(V, 1).tolist()} ->", "안" if ok.all() else "밖: " + ", ".join(f"{k[0]}@{k[1]} {'덜 준다' if a > h else '더 준다'}" for k, a, h, o in zip(KEYS, q, hi, ok) if not o))


if __name__ == "__main__":
    main()
