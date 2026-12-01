# 8단계: 세 판(r/R 0.15, 0.3, 0.6)마다 녹음(여린 -> 센)과 00 / 규칙으로 고른 설정의 믹스 1 -> 10 m/s(순서 난수). 인자: 음성 wav 폴더, 설정 이름
import sys, glob, struct, json, random
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
SR = 48000; N = int(.18 * SR); PICK = sys.argv[2]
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
    i = A.onset(x); z = x[max(0, i - 144):][:N].copy(); z = np.pad(z, (0, N - len(z))); z[:96] *= np.linspace(0, 1, 96); z[-960:] *= np.linspace(1, 0, 960)
    return z / np.sqrt((z[: int(.1 * SR)] ** 2).mean())
files = sorted(glob.glob(A.REF + '*-Snare.wav')); pk = [np.abs(A.load(p)[1][:, 9]).max() for p in files]; order = [int(q) for q in np.argsort(pk)]
def rec(rank):
    sr, d = A.load(files[order[rank - 1]]); return fin(rs(d[:, 9], sr))
mix = lambda n, v, r: fin(rs(f64(f'target/out/stage8/{n}_{v}_{r}_m0.f64') - f64(f'target/out/stage8/{n}_{v}_{r}_m1.f64'), 96000))
key, out, sil = {}, [], lambda t: np.zeros(int(t * SR))
def say(w):
    v = rd(f'{sys.argv[1]}/{w}.wav'); q = np.where(np.abs(v) > .01)[0]; v = v[q[0]: q[-1] + 1]; return v / np.abs(v).max() * .35
for trial, r in (('first', '0.15'), ('second', '0.3'), ('third', '0.6')):
    o = ['00', PICK]; random.SystemRandom().shuffle(o); key[trial] = {str(i + 1): k for i, k in enumerate(o)}
    pairs = [(rec(5), rec(25))] + [(mix(n, '1', r), mix(n, '10', r)) for n in o]; g = max(np.abs(z).max() for q in pairs for z in q)
    out += [say(trial), sil(.7)]
    for w, (a, b) in zip(('rec', '1', '2'), pairs): out += [say(w), sil(.3)] + [a / g * .7, sil(.35), b / g * .7, sil(.6)] * 2 + [sil(.4)]
    out += [sil(.8)]
z = np.concatenate(out); b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/s10_speak.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
json.dump(key, open('target/out/hybrid/s10_key.json', 'w'), ensure_ascii=False); print(round(len(z) / SR, 1), 's')
