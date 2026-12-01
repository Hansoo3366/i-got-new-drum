"""G1 3단계 판정(experiments/log.md "3단계"). 실행: python3 -I experiments/tools/stage3_report.py
입력: target/out/stage3/*.f64 (g1_stage3)와 cheap_air의 C8_off"""
import glob, os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import stage2_report as T

M, SR = T.M, T.SR
T.D = M.A.ROOT + "/target/out/stage3/"
NAMES = ["F25", "F5", "F10", "E25", "E5", "E10"]
BANDS = ((125, 250), (250, 500), (500, 1000), (1000, 2000), (2000, 4000), (4000, 8000))


def bands(x, sr):
    x = x[M.A.onset(x):][: int(0.1 * sr)]
    f, P = M.spectrum(x, sr)
    t = P[(f >= 60) & (f < 16000)].sum()
    return [10 * np.log10(P[(f >= a) & (f < b)].sum() / t) for a, b in BANDS]


def main():
    off = {(v, r): np.abs(np.frombuffer(open(f"{M.A.ROOT}/target/out/cheap_air/C8_off_{v}_{r}.f64", "rb").read(), "<f8")).max() for v, r in T.CONDS}
    res = {n: T.score(n) for n in NAMES}
    print("설정 | f_peak body_mid lf_drop hf_drop Q1 | (가)lf-hf [1/5/10] | hf_drop 1/5/10 | (나) | V5 | 2-10k 0-20/80-100 (F5 대비) | 통과 가나다라마 | 최대/OFF 중앙")
    for n, s in res.items():
        if s is None:
            print(n, "없음(발산 등) -> 실패")
            continue
        dl = np.median(s["L"] - res["F5"]["L"], 0)
        pk = np.median([np.abs(T.read(n, v, r)).max() / off[(v, r)] for v, r in T.CONDS])
        v = T.verdict(s)
        print(f"{n:4s} | " + " ".join(f"{q:6.2f}" for q in s["med"]) + f" | {s['diff']:5.1f} [" + " ".join(f"{q:5.1f}" for q in s["diffv"]) + "] | " + " ".join(f"{q:5.1f}" for q in s["hfv"]) +
              f" | {s['rise']:+5.1f} | {s['v5']}/15 | {dl[0]:+5.1f} {dl[1]:+5.1f} | " + "".join("O" if q else "X" for q in v) + (" 통과" if all(v) else "") + f" | {pk:.2f}")
    print("음성 대조 F5(base)는 다섯 가지에서 떨어짐:", not all(T.verdict(res["F5"])))
    print("인정(E25, E5, E10 모두 통과):", all(res[n] is not None and all(T.verdict(res[n])) for n in ("E25", "E5", "E10")))
    print("0-100 ms 대역(전체 60-16k 대비 dB), 15조건 중앙값: 125-250/250-500/500-1k/1-2k/2-4k/4-8k")
    for n in NAMES:
        print(f"  {n:4s}", np.round(np.median([bands(T.read(n, v, r), SR) for v, r in T.CONDS], 0), 1))
    files = sorted(glob.glob(M.A.REF + "*-Snare.wav"))
    pk = [np.abs(M.A.load(p)[1][:, 9]).max() for p in files]
    o = np.argsort(pk)
    for nm, idx in (("여린10", o[:10]), ("센10", o[-10:])):
        for c, ch in (("위", 9), ("아래", 8), ("OHL", 5)):
            q = [bands(M.A.load(files[i])[1][:, ch], M.A.load(files[i])[0]) for i in idx]
            print("  녹음", nm, c, np.round(np.median(q, 0), 1))


if __name__ == "__main__":
    main()
