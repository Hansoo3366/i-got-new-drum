# 3단계 청취: 1 = 녹음, 2·3 = 5 m/s r/R 0.3의 F5/E5(순서 난수), 4·5 = 10 m/s r/R 0.15의 F5/E5(순서 난수). 인자: 음성 wav 폴더
import sys, struct, json, random
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
SR = 48000; N = int(0.4 * SR)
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
def fin(x):
    i = A.onset(x); z = x[max(0, i - 240):][:N].copy(); z = np.pad(z, (0, N - len(z))); z[:240] *= np.linspace(0, 1, 240); z[-1440:] *= np.linspace(1, 0, 1440)
    return z / np.sqrt((z[:14400] ** 2).mean())
sr, d = A.load(A.REF + '16-Snare.wav'); clips = [fin(rs(d[:, 9], sr))]; key = {}
for pair, cond in (((2, 3), '5_0.3'), ((4, 5), '10_0.15')):
    o = ['F5', 'E5']; random.SystemRandom().shuffle(o)
    for num, k in zip(pair, o):
        key[str(num)] = k; clips.append(fin(rs(f64(f'target/out/stage3/{k}_{cond}.f64'), 96000)))
g = max(np.abs(c).max() for c in clips); sil = lambda s: np.zeros(int(s * SR)); out = []
for i, c in enumerate(clips):
    v = rd(f'{sys.argv[1]}/{i + 1}.wav'); w = np.where(np.abs(v) > .01)[0]; v = v[w[0]: w[-1] + 1]; v = v / np.abs(v).max() * .35
    out += [v, sil(.4), c / g * .7, sil(.6), c / g * .7, sil(1.0)]
z = np.concatenate(out); b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/s3_speak.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
json.dump(key, open('target/out/hybrid/s3_key.json', 'w')); print(round(len(z) / SR, 1), 's')
