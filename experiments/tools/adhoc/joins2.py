# 2단계 청취 파일: 녹음(위 16-Snare) -> C8 -> 규칙으로 고른 후보(g40). 48 kHz, 0-300 ms RMS 맞춤
import sys, struct, os
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
SR = 48000
f64 = lambda p: np.frombuffer(open(p, 'rb').read(), '<f8')
def rs(x, sr):
    n = int(round(len(x) * SR / sr)); X = np.fft.rfft(x); Y = np.zeros(n // 2 + 1, complex); k = min(len(X), len(Y)); Y[:k] = X[:k]
    return np.fft.irfft(Y, n) * n / len(x)
sr, d = A.load(A.REF + '16-Snare.wav')
D = 'target/out/stage2/'
out = []
for z in (rs(d[:, 9], sr), rs(f64(D + 'base_5_0.3.f64'), 96000), rs(f64(D + 'g40_5_0.3.f64'), 96000)):
    i = A.onset(z); z = z[max(0, i - 240):][:19200].copy(); z = np.pad(z, (0, 19200 - len(z)))
    z[:240] *= np.linspace(0, 1, 240); z[-2400:] *= np.linspace(1, 0, 2400); z /= np.sqrt((z[:14400] ** 2).mean())
    out += [z, np.zeros(int(.4 * SR))]
z = np.concatenate(out); z *= .85 / abs(z).max(); b = (z * 32767).astype('<i2').tobytes()
open('target/out/snare_cmp_s2.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
print(len(z) / SR, 's')
