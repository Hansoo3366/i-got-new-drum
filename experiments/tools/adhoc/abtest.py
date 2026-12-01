# 진단 청취: 몸통(ON/OFF) x 1.5 kHz 위(ON/합성 잡음). 순서는 시스템 난수, 정답은 target/out/hybrid/ab_key.json
import sys, struct, json, random
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
SR = 48000; N = int(0.4 * SR); t = np.arange(N) / SR; PRE = int(0.002 * SR)
f64 = lambda p: np.frombuffer(open(p, 'rb').read(), '<f8')
def rs(x, sr):
    n = int(round(len(x) * SR / sr)); X = np.fft.rfft(x); Y = np.zeros(n // 2 + 1, complex); k = min(len(X), len(Y)); Y[:k] = X[:k]
    return np.fft.irfft(Y, n) * n / len(x)
on, off = (rs(f64(p), 96000) for p in ('target/out/cheap_air/C4_longon_5_0.3.f64', 'target/out/hybrid/C4_off_long_5_0.3.f64'))
o = min(A.onset(on), A.onset(off)); cut = lambda x, o: x[max(o - PRE, 0):][:N].copy()
on, off = cut(on, o), cut(off, o)
sr, d = A.load(A.REF + '16-Snare.wav'); r = rs(d[:, 9], sr); rec = cut(r, A.onset(r))
def bp(x, lo, hi):
    X = np.fft.rfft(x); f = np.fft.rfftfreq(len(x), 1 / SR); X[(f < lo) | (f >= hi)] = 0; return np.fft.irfft(X, len(x))
tt = np.array([0, 3, 24, 118, 200, 285, 600.0]); LL = np.array([40, 0, 10, 20, 30, 40, 77.0]); shape = 10 ** (-np.interp(t * 1000, tt, LL) / 20)
M6 = int(0.6 * SR); rng = np.random.default_rng(20261130); W = np.fft.rfft(rng.standard_normal(M6)); f6 = np.fft.rfftfreq(M6, 1 / SR)
n100 = int(0.1 * SR); Eb = np.sum(off[:n100] ** 2); noise = np.zeros(N)
for lo, hi, L in [(1000, 2000, -19.3), (2000, 4000, -22.0), (4000, 8000, -23.6), (8000, 16000, -35.0)]:
    Y = W.copy(); Y[(f6 < lo) | (f6 >= hi)] = 0; y = np.fft.irfft(Y, M6)[:N] * shape; noise += np.sqrt(Eb * 10 ** (L / 10) / np.sum(y[:n100] ** 2)) * y
noise = bp(noise, 1500, 24001); lo = {k: bp(x, 0, 1500) for k, x in (('on', on), ('off', off))}; hi_on = bp(on, 1500, 24001)
mix = {'M': lo['on'] + hi_on, 'A': lo['on'] + noise, 'B': lo['off'] + hi_on, 'D': lo['off'] + noise}
assert np.abs(mix['M'] - on).max() < 1e-9 * np.abs(on).max()
def fin(x):
    x = x.copy(); x[:240] *= np.linspace(0, 1, 240); x[-1440:] *= np.linspace(1, 0, 1440); return x / np.sqrt((x[:14400] ** 2).mean())
order = list('MABD'); random.SystemRandom().shuffle(order)
gap = np.zeros(int(0.5 * SR)); seq = []
for c in [rec] + [mix[k] for k in order]: seq += [fin(c), gap]
z = np.concatenate(seq + seq); z = z / np.abs(z).max() * 0.7; b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/ab_test.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
json.dump({'2': order[0], '3': order[1], '4': order[2], '5': order[3]}, open('target/out/hybrid/ab_key.json', 'w'))
import drum_metrics as D
print(len(z) / SR, 's, RMS(0-300 ms) 맞춤 뒤 지표 [f_peak, body_mid, lf_drop, hf_drop, Q1]')
for k, x in [('녹음', rec), *mix.items()]: print(k, np.round(D.measure(x, SR), 1))
