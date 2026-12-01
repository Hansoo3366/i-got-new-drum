"""정리 3 표(experiments/log.md "정리 3"). 실행: python3 -I experiments/tools/layers_report.py
입력: target/out/layers(g1_layers)와 target/out/ablate의 S, Sci, Sc"""
import os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import decay as DC

ROOT = DC.M.A.ROOT + "/target/out/"
CONDS = ("1_0.3", "10_0.3", "5_0.6")
f = lambda p: np.frombuffer(open(ROOT + p, "rb").read(), "<f8")


def row(d, n):
    out = []
    for g in (lambda c: f(f"{d}/{n}_{c}_m0.f64"), lambda c: f(f"{d}/{n}_{c}_m0.f64") - f(f"{d}/{n}_{c}_m1.f64")):
        q = [DC.decay(g(c), 96000) for c in CONDS]
        out.append(np.median([[a[2][0], a[2][1], a[3][0], a[3][1]] for a in q], 0))
    return out


def main():
    rows = {"U6": ("layers", "U6"), "U8": ("layers", "U8"), "Sci": ("ablate", "Sci"), "U12": ("layers", "U12"), "U16": ("layers", "U16"), "U22": ("layers", "U22"),
            "Sc(I8)": ("ablate", "Sc"), "I12": ("layers", "I12"), "I22w": ("layers", "I22w"), "S": ("ablate", "S")}
    res = {}
    print("설정 | 윗마이크 500-1k @50/@100, 1-2k @50/@100 | 믹스 같은 순서")
    for n, (d, k) in rows.items():
        if not os.path.exists(ROOT + f"{d}/{k}_1_0.3_m0.f64"):
            print(n, "없음")
            continue
        a, b = row(d, k)
        res[n] = a[0]
        print(f"{n:7s} | " + " ".join(f"{v:6.1f}" for v in a) + " | " + " ".join(f"{v:6.1f}" for v in b))
    print("U8 대 Sci 파일 같음:", all((f(f"layers/U8_{c}_m0.f64") == f(f"ablate/Sci_{c}_m0.f64")).all() for c in CONDS))
    X = res
    print(f"S - U8 = {X['S'] - X['U8']:+.1f} dB = 격자 X(U22)-X(U8) {X['U22'] - X['U8']:+.1f} + 안쪽 X(I22w)-X(U22) {X['I22w'] - X['U22']:+.1f} + 벽 질량 X(S)-X(I22w) {X['S'] - X['I22w']:+.1f}")
    m = max((abs(X['U22'] - X['U8']), "격자"), (abs(X['I22w'] - X['U22']), "안쪽 공기"), (abs(X['S'] - X['I22w']), "벽 질량"))
    print("가장 큰 몫:", m[1], "| 22층에서 수렴(|X(U16)-X(U22)| <= 1):", abs(X["U16"] - X["U22"]) <= 1, f"({X['U16'] - X['U22']:+.2f})")
    u = [X[k] for k in ("U6", "U8", "U12", "U16", "U22")]
    d = np.diff(u)
    print("U6..U22:", np.round(u, 1), "단조:", bool((d >= 0).all() or (d <= 0).all()))


if __name__ == "__main__":
    main()
