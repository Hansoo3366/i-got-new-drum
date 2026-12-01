"""G1 4단계 판정(experiments/log.md "4단계"). 실행: python3 -I experiments/tools/stage4_report.py
입력: target/out/stage4/*.f64 (g1_stage4)와 cheap_air의 C8_off"""
import os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import stage2_report as T
import stage3_report as S3
from stripes import stripes

M, SR = T.M, T.SR
T.D = M.A.ROOT + "/target/out/stage4/"
ALL = [f"L{b >> 3 & 1}W{b >> 2 & 1}E{b >> 1 & 1}D{b & 1}" for b in range(16)]


def main():
    off = {(v, r): np.abs(np.frombuffer(open(f"{M.A.ROOT}/target/out/cheap_air/C8_off_{v}_{r}.f64", "rb").read(), "<f8")).max() for v, r in T.CONDS}
    res, extra = {}, {}
    for n in ALL:
        res[n] = T.score(n)
        if res[n] is None:
            continue
        X = [T.read(n, v, r) for v, r in T.CONDS]
        extra[n] = (np.median([stripes(x, SR) for x in X]), np.median([np.abs(x).max() / off[c] for x, c in zip(X, T.CONDS)]),
                    np.median([S3.bands(x, SR) for x in X], 0))
    print("설정 | f_peak body_mid lf_drop hf_drop Q1 | (가)lf-hf | (나) | V5 | hf_drop 1/5/10 | 통과 가나다라마 | R | 최대/OFF | 125-250 250-500")
    for n in ALL:
        s = res[n]
        if s is None:
            print(n, "없음(발산 등) -> 실패")
            continue
        v = T.verdict(s)
        r, pk, b = extra[n]
        print(f"{n} | " + " ".join(f"{q:6.2f}" for q in s["med"]) + f" | {s['diff']:5.1f} | {s['rise']:+5.1f} | {s['v5']}/15 | " + " ".join(f"{q:5.1f}" for q in s["hfv"]) +
              " | " + "".join("O" if q else "X" for q in v) + (" 통과" if all(v) else "") + f" | {r:.2f} | {pk:.2f} | {b[0]:5.1f} {b[1]:5.1f}")
    ok = {n: res[n] is not None and all(T.verdict(res[n])) for n in ALL}
    print("음성 대조 L0W0E0D0는 떨어짐:", not ok["L0W0E0D0"])
    flip = lambda n, i: n[: 2 * i + 1] + ("0" if n[2 * i + 1] == "1" else "1") + n[2 * i + 2:]
    print("통과:", [n for n in ALL if ok[n]], "| 인정(통과 + 이웃 4개 중 2개 이상 통과):", [n for n in ALL if ok[n] and sum(ok[flip(n, i)] for i in range(4)) >= 2])
    print("주효과(있음 - 없음, 8쌍 평균): hf_drop, R, 최대/OFF, 250-500 비율")
    for i, name in enumerate("LWED"):
        a = [n for n in ALL if n[2 * i + 1] == "1" and res[n]]
        f = lambda g: np.mean([g(n) - g(flip(n, i)) for n in a if res[flip(n, i)]])
        print(f"  {name}: {f(lambda n: res[n]['med'][3]):+6.2f} {f(lambda n: extra[n][0]):+6.3f} {f(lambda n: extra[n][1]):+6.2f} {f(lambda n: extra[n][2][1]):+6.2f}")


if __name__ == "__main__":
    main()
