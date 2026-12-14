"""G4-1 시험 5: 직육면체 ISM 독립 오라클(numpy).

Rust 구현(축마다 정수 k)과 다른 표기인 Allen & Berkley(1979)의 (p, m)으로 이미지를 다시 만든다.
  x = (1 − 2p)·x_s + 2mL,  벽 x=0 반사 |m − p|회, 벽 x=L 반사 |m|회,  차수 = Σ(|m − p| + |m|)
진폭 Π β^횟수 · exp(−a d)/(4π d), β = √(1 − α). RIR은 같은 정의의 Hann 창 sinc(반폭 L)로 다시 만든다.

사용: python3 -I experiments/tools/ism_oracle.py target/g4_ism.json
등록 기준: 이미지 수 같음, 지연 |Δ| ≤ 1e-12 s, 진폭 상대 ≤ 1e-12, RIR ≤ 1e-12·max, Sabine/Eyring 상대 ≤ 1e-12.
"""
import json
import sys

import numpy as np


def images(case):
    L = case["dimensions_m"]
    s = case["source"]
    beta = np.sqrt(1.0 - np.array(case["alpha"]))
    n = case["max_order"]
    out = []
    rng = range(-n - 1, n + 2)
    for px in (0, 1):
        for py in (0, 1):
            for pz in (0, 1):
                for mx in rng:
                    for my in rng:
                        for mz in rng:
                            hits = [abs(mx - px), abs(mx), abs(my - py), abs(my), abs(mz - pz), abs(mz)]
                            if sum(hits) > n:
                                continue
                            pos = [(1 - 2 * p) * c + 2 * m * l for p, c, m, l in zip((px, py, pz), s, (mx, my, mz), L)]
                            refl = float(np.prod([b ** h for b, h in zip(beta, hits)]))
                            out.append((pos, refl))
    return out


def arrivals(case):
    mic = np.array(case["mic"])
    c, a = case["sound_speed"], case["air_np_per_m"]
    res = []
    for pos, refl in images(case):
        d = float(np.linalg.norm(np.array(pos) - mic))
        res.append((d / c, refl * np.exp(-a * d) / (4 * np.pi * d)))
    return res


def rir(case, arr):
    fs, L, lead = case["fs"], case["sinc_half"], case["lead"]
    h = np.zeros(len(case["rir"]))
    n = np.arange(len(h)) - lead
    for t, amp in arr:
        x = n - t * fs
        m = np.abs(x) <= L
        sinc = np.where(x[m] == 0, 1.0, np.sin(np.pi * x[m]) / np.where(x[m] == 0, 1.0, np.pi * x[m]))
        h[m] += amp * sinc * 0.5 * (1 + np.cos(np.pi * x[m] / L))
    return h


def rt60(case):
    lx, ly, lz = case["dimensions_m"]
    al = np.array(case["alpha"])
    area = np.array([ly * lz, ly * lz, lx * lz, lx * lz, lx * ly, lx * ly])
    v = lx * ly * lz
    k = 24 * np.log(10) / case["sound_speed"]
    sab = k * v / float(np.sum(area * al))
    mean = float(np.sum(area * al)) / float(np.sum(area))
    ey = 0.0 if mean >= 1 else k * v / (-float(np.sum(area)) * np.log(1 - mean))
    return sab, ey


def main():
    cases = json.load(open(sys.argv[1]))
    ok = True
    for i, case in enumerate(cases):
        mine = sorted(arrivals(case))
        theirs = sorted(tuple(x) for x in case["images"])
        same_count = len(mine) == len(theirs)
        dt = max(abs(a[0] - b[0]) for a, b in zip(mine, theirs))
        da = max(abs(a[1] - b[1]) / abs(b[1]) for a, b in zip(mine, theirs))
        h = rir(case, mine)
        r = np.array(case["rir"])
        dh = float(np.max(np.abs(h - r)) / np.max(np.abs(r)))
        sab, ey = rt60(case)
        ds = abs(sab - case["sabine_s"]) / sab
        de = abs(ey - case["eyring_s"]) / ey
        passed = same_count and dt <= 1e-12 and da <= 1e-12 and dh <= 1e-12 and ds <= 1e-12 and de <= 1e-12
        ok &= passed
        print(
            f"사례 {i}: 이미지 {len(mine)}/{len(theirs)}, 지연 최대차 {dt:.3e} s, 진폭 상대 최대차 {da:.3e}, "
            f"RIR 최대차/최대 {dh:.3e}, Sabine {sab:.6f} s(차 {ds:.1e}), Eyring {ey:.6f} s(차 {de:.1e}) "
            f"→ {'통과' if passed else '불합격'}"
        )
    print("전체:", "통과" if ok else "불합격")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
