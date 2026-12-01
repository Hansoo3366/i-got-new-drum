# 한 번 친 소리의 수치 비교(사후, 참고): 녹음 / NESS snare4 1975 ms / base / L1W0E1D1. 앞 190 ms. NESS는 AAC, 앞 타격 꼬리 있음
import sys, struct
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
import drum_metrics as M
from stripes import stripes
SR = 48000
def rs(x, sr):
    n = int(round(len(x) * SR / sr)); X = np.fft.rfft(x); Y = np.zeros(n // 2 + 1, complex); k = min(len(X), len(Y)); Y[:k] = X[:k]
    return np.fft.irfft(Y, n) * n / len(x)
b = open('target/out/ness/ness_speak.wav', 'rb').read(); w = np.frombuffer(b[44:], '<i2') / 32767.0
x = w[int(.894 * SR): int(3.395 * SR)]; s = int(1.975 * SR) - int(.003 * SR)
sr, d = A.load(A.REF + '16-Snare.wav'); f = lambda n: rs(np.frombuffer(open(f'target/out/stage4/{n}_5_0.3.f64', 'rb').read(), '<f8'), 96000)
src = {'녹음 위': rs(d[:, 9], sr), '녹음 OHL': rs(d[:, 5], sr), 'NESS': x[s:], 'base': f('L0W0E0D0'), 'L1W0E1D1': f('L1W0E1D1')}
B = ((125, 250), (250, 500), (500, 1000), (1000, 2000), (2000, 4000), (4000, 8000))
print('0-100 ms 대역 dB(60-16k 대비) | 100-180 ms 대역 dB(같은 대역 0-20 ms 대비) | 피크까지 ms | 줄무늬 R')
for n, z in src.items():
    z = z[A.onset(z):][: int(.19 * SR)]; F, P = M.spectrum(z[: int(.1 * SR)], SR); t = P[(F >= 60) & (F < 16000)].sum()
    q = [10 * np.log10(P[(F >= a) & (F < c)].sum() / t) for a, c in B]; r = []
    for a, c in B:
        y = M.bandpass(z, SR, a, c) ** 2; r.append(10 * np.log10(y[int(.1 * SR): int(.18 * SR)].mean() / y[: int(.02 * SR)].mean()))
    print(f'{n:9s}', np.round(q, 1), '|', np.round(r, 1), '|', round(np.abs(z).argmax() / SR * 1e3, 1), '|', round(stripes(z, SR), 2))
