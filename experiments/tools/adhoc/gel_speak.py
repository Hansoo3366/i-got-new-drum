# 9단계: 세 판마다 녹음과 G0(젤 없음) / G1(가장자리 젤 한 개)의 믹스(순서 난수). 인자: 음성 wav 폴더
import sys, glob, struct, json, random
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
import drum_metrics as M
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
key, out, sil = {}, [], lambda t: np.zeros(int(t * SR))
for trial, rank, c in (('first', 5, '1_0.3'), ('second', 25, '10_0.3'), ('third', 15, '5_0.6')):
    sr, d = A.load(files[order[rank - 1]]); v = c.split('_')[0]
    g9 = lambda n: rs(f64(f'target/out/stage9/{n}_{c}_m0.f64') - f64(f'target/out/stage9/{n}_{c}_m1.f64'), 96000)
    src = {'G0': fin(g9('G0')), 'G1': fin(g9('G1'))}; o = list(src); R.shuffle(o); key[trial] = {str(i + 1): k for i, k in enumerate(o)}
    clips = [fin(rs(d[:, 9], sr))] + [src[k] for k in o]; g = max(np.abs(z).max() for z in clips)
    out += [say(trial), sil(.7)]
    for w, z in zip(('rec', '1', '2'), clips): out += [say(w), sil(.3), z / g * .7, sil(.4), z / g * .7, sil(.7)]
    out += [sil(.8)]
z = np.concatenate(out); b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/gel_speak.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
json.dump(key, open('target/out/hybrid/gel_key.json', 'w')); print(round(len(z) / SR, 1), 's')
