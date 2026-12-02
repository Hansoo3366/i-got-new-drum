# 정리 4: ignd render로 뽑은 프리셋 WAV(Sc) 대 S. (가) 셋 중 다른 하나 5문항(preset1.wav), (나) 녹음에 가까운 것 세 판(preset2.wav). 인자: 음성 wav 폴더
import sys, glob, struct, json, random
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
SR = 48000; N = int(.38 * SR); R = random.SystemRandom()
f64 = lambda p: np.frombuffer(open(p, 'rb').read(), '<f8')
def rd(p):
    b = open(p, 'rb').read(); i = 12; bits = 16
    while i + 8 <= len(b):
        n = struct.unpack('<I', b[i + 4: i + 8])[0]
        if b[i: i + 4] == b'fmt ': bits = struct.unpack('<H', b[i + 22: i + 24])[0]
        if b[i: i + 4] == b'data':
            d = b[i + 8: i + 8 + n]
            if bits == 24:
                a = np.frombuffer(d[: len(d) // 3 * 3], np.uint8).reshape(-1, 3).astype(np.int32)
                v = a[:, 0] | a[:, 1] << 8 | a[:, 2] << 16; v = np.where(v >= 1 << 23, v - (1 << 24), v); return v / 8388607.0
            return np.frombuffer(d[: n - n % 2], '<i2') / 32767.0
        i += 8 + n + n % 2
def rs(x, sr):
    n = int(round(len(x) * SR / sr)); X = np.fft.rfft(x); Y = np.zeros(n // 2 + 1, complex); k = min(len(X), len(Y)); Y[:k] = X[:k]
    return np.fft.irfft(Y, n) * n / len(x)
def fin(x):
    i = A.onset(x); z = x[max(0, i - 144):][:N].copy(); z = np.pad(z, (0, N - len(z))); z[:96] *= np.linspace(0, 1, 96); z[-1440:] *= np.linspace(1, 0, 1440)
    return z / np.sqrt((z[:14400] ** 2).mean())
def say(w):
    v = rd(f'{sys.argv[1]}/{w}.wav'); q = np.where(np.abs(v) > .01)[0]; v = v[q[0]: q[-1] + 1]; return v / np.abs(v).max() * .35
src = {'Sc': lambda c: rd(f'target/out/preset/{c}.wav'), 'S': lambda c: f64(f'target/out/preset/S_{c}.f64'), 'C': lambda c: f64(f'target/out/preset/C_{c}.f64')}
sil = lambda t: np.zeros(int(t * SR))
def wav(p, out):
    z = np.concatenate(out); b = (z * 32767).astype('<i2').tobytes()
    open(p, 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
    print(p, round(len(z) / SR, 1), 's')
CONDS = ('1_0.3', '10_0.3', '5_0.6'); items = [('Sc', c) for c in CONDS] + [('C', c) for c in R.sample(CONDS, 2)]; R.shuffle(items)
key, sets = {'odd': [], 'pick': {}}, []
for n, c in items:
    a, b = fin(src['S'](c)), fin(src[n](c)); odd = R.randrange(3); single = R.random() < .5
    sets.append([(b if single else a) if j == odd else (a if single else b) for j in range(3)]); key['odd'].append({'var': n, 'cond': c, 'odd': odd + 1})
g = max(np.abs(z).max() for q in sets for z in q); out = []
for i, q in enumerate(sets):
    out += [say(f'q{i + 1}'), sil(.5)]
    for _ in range(2): out += [q[0] / g * .8, sil(.3), q[1] / g * .8, sil(.3), q[2] / g * .8, sil(.8)]
    out += [sil(.6)]
wav('target/out/hybrid/preset1.wav', out)
files = sorted(glob.glob(A.REF + '*-Snare.wav')); pk = [np.abs(A.load(p)[1][:, 9]).max() for p in files]; order = [int(q) for q in np.argsort(pk)]
out = []
for trial, rank, c in (('first', 5, '1_0.3'), ('second', 25, '10_0.3'), ('third', 15, '5_0.6')):
    sr, d = A.load(files[order[rank - 1]]); o = ['Sc', 'S']; R.shuffle(o); key['pick'][trial] = {str(i + 1): k for i, k in enumerate(o)}
    clips = [fin(rs(d[:, 9], sr))] + [fin(src[n](c)) for n in o]; g = max(np.abs(z).max() for z in clips)
    out += [say(trial), sil(.7)]
    for w, z in zip(('rec', '1', '2'), clips): out += [say(w), sil(.3), z / g * .7, sil(.4), z / g * .7, sil(.7)]
    out += [sil(.8)]
wav('target/out/hybrid/preset2.wav', out)
json.dump(key, open('target/out/hybrid/preset_key.json', 'w'))
