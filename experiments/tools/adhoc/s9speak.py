# 7단계 나: 세 판마다 녹음과 Q1 믹스(음높이 정렬) / P1 믹스 / P1 Dry(순서 난수). 인자: 음성 wav 폴더
import sys, glob, struct, json, random
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
SR = 48000; N = int(.38 * SR)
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
files = sorted(glob.glob(A.REF + '*-Snare.wav')); pk = [np.abs(A.load(p)[1][:, 9]).max() for p in files]; order = [int(q) for q in np.argsort(pk)]
def pick(rank):
    while files[order[rank - 1]].split('/')[-1].startswith('16-'): rank += 1
    return files[order[rank - 1]]
S = lambda n, t, c: f64(f'target/out/stage6/{n}_{c}_{t}.f64')
Q = lambda t, c: f64(f'target/out/stage7/Q1_{c}_{t}.f64')
key, out, sil = {}, [], lambda t: np.zeros(int(t * SR))
say = lambda w: (lambda v: v / np.abs(v).max() * .35)((lambda v: v[np.where(np.abs(v) > .01)[0][0]: np.where(np.abs(v) > .01)[0][-1] + 1])(rd(f'{sys.argv[1]}/{w}.wav')))
for trial, rank, c in (('first', 5, '1_0.3'), ('second', 25, '10_0.3'), ('third', 15, '5_0.6')):
    sr, d = A.load(pick(rank)); rec = fin(rs(d[:, 9], sr))
    src = {'Q1 믹스': fin(rs(Q('m0', c) - Q('m1', c), 96000)), 'P1 믹스': fin(rs(S('P1', 'm0', c) - S('P1', 'm1', c), 96000)), 'P1 Dry': fin(rs(S('P1', 'dry', c), 96000))}
    o = list(src); random.SystemRandom().shuffle(o); key[trial] = {str(i + 1): k for i, k in enumerate(o)}
    clips = [rec] + [src[k] for k in o]; g = max(np.abs(z).max() for z in clips)
    out += [say(trial), sil(.7)]
    for w, z in zip(('rec', '1', '2', '3'), clips): out += [say(w), sil(.3), z / g * .7, sil(.4), z / g * .7, sil(.7)]
    out += [sil(.8)]
z = np.concatenate(out); b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/s9_speak.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
json.dump(key, open('target/out/hybrid/s9_key.json', 'w'), ensure_ascii=False); print(round(len(z) / SR, 1), 's', [pick(r).split('/')[-1] for r in (5, 25, 15)])
