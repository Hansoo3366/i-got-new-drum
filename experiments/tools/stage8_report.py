"""G1 8단계 판정(experiments/log.md "8단계"). 실행: python3 -I experiments/tools/stage8_report.py
입력: target/out/stage8/*.f64 (g1_stage8)"""
import glob, os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import stage6_report as R
import strength as S

M, SR, D = R.M, 96000, R.M.A.ROOT + "/target/out/stage8/"
V, P = ("1", "5", "10"), ("0.15", "0.3", "0.6")
ALL = ["00", "E0", "0S", "ES", "Em", "Ep", "Sm", "Sp"]
NEIGHBOR = {"E0": ["Em", "Ep"], "0S": ["Sm", "Sp"], "ES": ["Em", "Ep", "Sm", "Sp"]}


def read(n, v, r, ch):
    p = f"{D}{n}_{v}_{r}_{ch}.f64"
    return np.frombuffer(open(p, "rb").read(), "<f8") if os.path.exists(p) else None


def table(n, ch):
    """속도마다 세 위치의 중앙값 (중심, 2-10k, hf_drop)"""
    return np.array([np.median([S.vector(read(n, v, r, ch), SR) for r in P], 0) for v in V])


def verdict(t):
    c, h, d = t[:, 0], t[:, 1], t[:, 2]
    return [bool(c[0] < c[1] < c[2] and c[2] / c[0] >= 1.2), bool(h[0] < h[1] < h[2] and h[2] - h[0] >= 2), bool(d[2] - d[0] >= 4)]


def main():
    rec = []
    for p in sorted(glob.glob(M.A.REF + "*-Snare.wav")):
        sr, x = M.A.load(p)
        rec.append(R.vector(x[:, 9], sr))
    lo, hi = np.percentile(rec, 10, axis=0), np.percentile(rec, 90, axis=0)
    print("설정 | 윗마이크 중심 1/5/10 (비) | 2-10k 1/5/10 (차) | hf_drop 1/5/10 (차) | 가나다 | 11개(9조건, 윗) | 아랫마이크 중심비, 2-10k 차, hf_drop 차")
    ok, count, key = {}, {}, {}
    for n in ALL:
        if any(read(n, v, r, "m0") is None for v in V for r in P):
            print(n, "없음(발산 등) -> 실패")
            ok[n] = False
            continue
        t, b = table(n, "m0"), table(n, "m1")
        med = np.median([R.vector(read(n, v, r, "m0"), SR) for v in V for r in P], 0)
        q, count[n] = verdict(t), int(((med >= lo) & (med <= hi)).sum())
        ok[n], key[n] = all(q), (sum(q), t[2, 2] - t[0, 2])
        f = lambda a, k=1: " ".join(f"{x:.{k}f}" for x in a)
        print(f"{n} | {f(t[:, 0], 0)} ({t[2, 0] / t[0, 0]:.2f}) | {f(t[:, 1])} ({t[2, 1] - t[0, 1]:+.1f}) | {f(t[:, 2])} ({t[2, 2] - t[0, 2]:+.1f}) | " +
              "".join("O" if x else "X" for x in q) + (" 통과" if ok[n] else "") + f" | {count[n]}/11 | {b[2, 0] / b[0, 0]:.2f}, {b[2, 1] - b[0, 1]:+.1f}, {b[2, 2] - b[0, 2]:+.1f}")
    print("음성 대조 00은 떨어짐:", not ok["00"])
    for n, nb in NEIGHBOR.items():
        print(f"{n}: 통과 {ok[n]}, 이웃 {nb} 통과 {[ok[x] for x in nb]}, 개수 {count.get(n)} 대 00의 {count.get('00')}",
              "-> 인정" if ok[n] and any(ok[x] for x in nb) and count[n] >= count["00"] - 2 else "-> 인정 안 됨")
    print("청취용(규칙): ", max((n for n in key if n != "00"), key=lambda n: key[n]))


if __name__ == "__main__":
    main()
