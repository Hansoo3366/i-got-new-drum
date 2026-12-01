"""대역별 감쇠(experiments/log.md "뮤트"): 온셋 뒤 20 ms 창의 레벨을 0–20 ms 대비 dB로. 사후 참고 도구."""
import glob, os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import drum_metrics as M

BANDS = ((100, 250), (250, 500), (500, 1000), (1000, 2000), (2000, 4000), (4000, 8000))
TIMES = (50, 100, 150, 200, 300)


def decay(x, sr):
    x = np.asarray(x, float)
    x = x[M.A.onset(x):][: int(0.4 * sr)]
    out = []
    for a, b in BANDS:
        y = M.bandpass(x, sr, a, b) ** 2
        z = lambda t: 10 * np.log10(y[int(t * sr / 1e3): int((t + 20) * sr / 1e3)].mean() + 1e-30)
        out.append([z(t) - z(0) for t in TIMES])
    return np.array(out)


def main():
    files = sorted(glob.glob(M.A.REF + "*-Snare.wav"))
    order = np.argsort([np.abs(M.A.load(p)[1][:, 9]).max() for p in files])
    rows = {}
    for nm, idx in (("녹음 위 여린10", order[:10]), ("녹음 위 센10", order[19:])):
        rows[nm] = np.median([decay(M.A.load(files[i])[1][:, 9], M.A.load(files[i])[0]) for i in idx], 0)
    D = M.A.ROOT + "/target/out/"
    f = lambda p: np.frombuffer(open(D + p, "rb").read(), "<f8")
    for n in ("S", "Sci"):
        for lab, g in (("믹스", lambda c: f(f"ablate/{n}_{c}_m0.f64") - f(f"ablate/{n}_{c}_m1.f64")), ("윗", lambda c: f(f"ablate/{n}_{c}_m0.f64"))):
            rows[f"{n} {lab}"] = np.median([decay(g(c), 96000) for c in ("1_0.3", "10_0.3", "5_0.6")], 0)
    print("0–20 ms 대비 dB,", "창 시작", TIMES, "ms")
    for n, t in rows.items():
        print(n)
        for (a, b), q in zip(BANDS, t):
            print(f"   {a}-{b}: " + " ".join(f"{v:6.1f}" for v in q))


if __name__ == "__main__":
    main()
