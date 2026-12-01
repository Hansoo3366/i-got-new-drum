"""세기 의존 지표(experiments/log.md "8단계"): 0–100 ms의 스펙트럼 중심(60–16k Hz)과 2–10 kHz 비율[dB], hf_drop.
직접 실행하면 녹음(여린 10 / 가운데 9 / 센 10)과 7단계 Q1의 값을 낸다."""
import glob, os, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import drum_metrics as M

NAMES = ["중심 Hz", "2-10k dB", "hf_drop"]


def vector(x, sr):
    x = np.asarray(x, float)
    z = x[M.A.onset(x):]
    f, P = M.spectrum(z[: int(0.1 * sr)], sr)
    m = (f >= 60) & (f < 16000)
    hf = (f >= 2000) & (f < 10000)
    return [float((f[m] * P[m]).sum() / P[m].sum()), float(10 * np.log10(P[hf].sum() / P[m].sum())), M.measure(x[: int(0.16 * sr)] if sr == 96000 else x, sr)[3]]


def main():
    files = sorted(glob.glob(M.A.REF + "*-Snare.wav"))
    order = np.argsort([np.abs(M.A.load(p)[1][:, 9]).max() for p in files])
    for c, k in M.CHANNELS.items():
        for nm, idx in (("여린", order[:10]), ("가운데", order[10:19]), ("센", order[19:])):
            v = []
            for i in idx:
                sr, x = M.A.load(files[i])
                v.append(vector(x[:, k], sr))
            print(f"녹음 {c} {nm}", np.round(np.median(v, 0), 1))
    D = M.A.ROOT + "/target/out/stage7/"
    for ch in ("m0", "m1"):
        for v in ("1", "5", "10"):
            X = [np.frombuffer(open(f"{D}Q1_{v}_{r}_{ch}.f64", "rb").read(), "<f8") for r in ("0.15", "0.3", "0.6")]
            print(f"Q1 {ch} {v} m/s", np.round(np.median([vector(x, 96000) for x in X], 0), 1))


if __name__ == "__main__":
    main()
