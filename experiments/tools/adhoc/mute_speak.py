# 진단: Sci 믹스의 500-2000 Hz만 녹음의 감쇠로 줄인 것(M)과 Sci를 녹음과 비교(세 판, 순서 난수). 인자: 음성 wav 폴더
import sys, glob, struct, json, random
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
import drum_metrics as M
import decay as DC
SR = 48000; N = int(.38 * SR); R = random.SystemRandom()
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
    i = A.onset(x); z = x[max(0, i - 144):][:N].copy(); z = np.pad(z, (0, N - len(z))); z[:96] *= np.linspace(0, 1, 96); z[-1440:] *= np.linspace(1, 0, 1440)
    return z / np.sqrt((z[:14400] ** 2).mean())
def say(w):
    v = rd(f'{sys.argv[1]}/{w}.wav'); q = np.where(np.abs(v) > .01)[0]; v = v[q[0]: q[-1] + 1]; return v / np.abs(v).max() * .35
files = sorted(glob.glob(A.REF + '*-Snare.wav')); pk = [np.abs(A.load(p)[1][:, 9]).max() for p in files]; order = [int(q) for q in np.argsort(pk)]
GROUP = {'1': order[:10], '5': order[10:19], '10': order[19:]}
rec_decay = {v: np.median([DC.decay(A.load(files[i])[1][:, 9], A.load(files[i])[0]) for i in g], 0) for v, g in GROUP.items()}
def mute(x, v):
    """500-1000, 1000-2000 Hz만 줄인다"""
    d, o = DC.decay(x, SR), A.onset(x); y = x.copy(); t = (np.arange(len(x)) - o) / SR * 1e3
    for k in (2, 3):
        a, b = DC.BANDS[k]; g = np.minimum(rec_decay[v][k] - d[k], 0)
        G = np.interp(t, [10] + [q + 10 for q in DC.TIMES], np.concatenate([[0], g]))
        p = M.bandpass(x, SR, a, b); y += p * (10 ** (G / 20) - 1)
    return y
key, out, sil = {}, [], lambda t: np.zeros(int(t * SR))
for trial, rank, c in (('first', 5, '1_0.3'), ('second', 25, '10_0.3'), ('third', 15, '5_0.6')):
    sr, d = A.load(files[order[rank - 1]]); v = c.split('_')[0]
    x = rs(f64(f'target/out/ablate/Sci_{c}_m0.f64') - f64(f'target/out/ablate/Sci_{c}_m1.f64'), 96000); y = mute(x, v)
    src = {'Sci': fin(x), 'M': fin(y)}; o = list(src); R.shuffle(o); key[trial] = {str(i + 1): k for i, k in enumerate(o)}
    print(c, '50/100/150/200/300 ms 500-1k, 1-2k: 전', np.round(DC.decay(x, SR)[2:4], 1).tolist(), '후', np.round(DC.decay(y, SR)[2:4], 1).tolist(), '녹음', np.round(rec_decay[v][2:4], 1).tolist())
    clips = [fin(rs(d[:, 9], sr))] + [src[k] for k in o]; g = max(np.abs(z).max() for z in clips)
    out += [say(trial), sil(.7)]
    for w, z in zip(('rec', '1', '2'), clips): out += [say(w), sil(.3), z / g * .7, sil(.4), z / g * .7, sil(.7)]
    out += [sil(.8)]
z = np.concatenate(out); b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/mute_speak.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
json.dump(key, open('target/out/hybrid/mute_key.json', 'w')); print(round(len(z) / SR, 1), 's')
