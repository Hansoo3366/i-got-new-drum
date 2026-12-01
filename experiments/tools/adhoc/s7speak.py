# 6단계 청취: 1 = 녹음 위, 2-5 = NESS의 한 번 / P1 윗마이크 / P1 믹스(윗 - 아래) / 차(C8) (순서 난수). 인자: 음성 wav 폴더. 입력: target/out/ness/ness_speak.wav
import sys, struct, json, random
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
import drum_metrics as M
SR = 48000
f64 = lambda p: np.frombuffer(open(p, 'rb').read(), '<f8')
def rs(x, sr):
    n = int(round(len(x) * SR / sr)); X = np.fft.rfft(x); Y = np.zeros(n // 2 + 1, complex); k = min(len(X), len(Y)); Y[:k] = X[:k]
    return np.fft.irfft(Y, n) * n / len(x)
def rd(p):
    b = open(p, 'rb').read(); i = 12
    while i + 8 <= len(b):
        n = struct.unpack('<I', b[i + 4: i + 8])[0]
        if b[i: i + 4] == b'data': return np.frombuffer(b[i + 8: i + 8 + n - n % 2], '<i2') / 32767.0
        i += 8 + n + n % 2
w = rd('target/out/ness/ness_speak.wav'); best = None
for i, (a, b) in enumerate(((0.894, 3.395), (4.844, 7.341), (8.856, 11.961))):
    x = w[int(a * SR): int(b * SR)]; y = M.bandpass(x, SR, 60, 500); n = int(.005 * SR); e = np.array([np.sqrt((y[j: j + n] ** 2).mean()) for j in range(0, len(y) - n, n)])
    hits = []
    for j in range(4, len(e)):
        if e[j] > 2 * e[j - 4: j].mean() and e[j] > 0.05 * e.max() and (not hits or j - hits[-1] >= 8): hits.append(j)
    print(f'snare{i + 4} 타격(ms):', [h * 5 for h in hits])
    for h, nx in zip(hits, hits[1:] + [len(e)]):
        if best is None or nx - h > best[0]: best = (nx - h, i, h, x)
gap_ms = best[0] * 5; s = best[2] * int(.005 * SR) - int(.003 * SR); one = best[3][max(s, 0):]; dur = min(140, gap_ms - 5)
print(f'고른 것: snare{best[1] + 4} {best[2] * 5} ms, 다음 타격까지 {gap_ms} ms -> 길이 {dur} ms')
N = int(dur / 1000 * SR); pre = int(.003 * SR)
def fin(x, raw=False):
    i = pre if raw else A.onset(x); z = x[max(0, i - pre):][:N].copy(); z = np.pad(z, (0, N - len(z))); z[:96] *= np.linspace(0, 1, 96); z[-960:] *= np.linspace(1, 0, 960)
    return z / np.sqrt((z[: int(.08 * SR)] ** 2).mean())
P = lambda i: f64(f'target/out/stage6/P1_5_0.3_m{i}.f64')
S = lambda t: f64(f'target/out/split5/L_5_0.3_{t}.f64')
sr, d = A.load(A.REF + '16-Snare.wav'); src = {'ness': fin(one, True), 'P1 윗마이크': fin(rs(P(0), 96000)), 'P1 믹스': fin(rs(P(0) - P(1), 96000)), '차': fin(rs(S('b') - S('r'), 96000))}
o = list(src); random.SystemRandom().shuffle(o); clips = [fin(rs(d[:, 9], sr))] + [src[k] for k in o]
g = max(np.abs(c).max() for c in clips); sil = lambda t: np.zeros(int(t * SR)); out = []
for i, c in enumerate(clips):
    v = rd(f'{sys.argv[1]}/{i + 1}.wav'); q = np.where(np.abs(v) > .01)[0]; v = v[q[0]: q[-1] + 1]; v = v / np.abs(v).max() * .35
    out += [v, sil(.4), c / g * .7, sil(.5), c / g * .7, sil(.5), c / g * .7, sil(1.0)]
z = np.concatenate(out); b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/s7_speak.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
json.dump({str(i + 2): k for i, k in enumerate(o)}, open('target/out/hybrid/s7_key.json', 'w')); print(round(len(z) / SR, 1), 's')
