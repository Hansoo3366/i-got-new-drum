# 연주 패턴 청취: 녹음 타격을 이어 붙인 패턴 대 모델(Q1 믹스 = 윗마이크 - 아랫마이크) 패턴. 저장소 맨 위에서 실행.
import sys, glob, struct
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
SR = 48000; N = int(.40 * SR); STEP = int(.156 * SR)
rng = np.random.default_rng(20261201)
f64 = lambda p: np.frombuffer(open(p, 'rb').read(), '<f8')
def rs(x, sr):
    n = int(round(len(x) * SR / sr)); X = np.fft.rfft(x); Y = np.zeros(n // 2 + 1, complex); k = min(len(X), len(Y)); Y[:k] = X[:k]
    return np.fft.irfft(Y, n) * n / len(x)
def cut(x):
    i = A.onset(x); z = x[max(0, i - 144):][:N].copy(); z = np.pad(z, (0, N - len(z))); z[:96] *= np.linspace(0, 1, 96); z[-1440:] *= np.linspace(1, 0, 1440)
    return z
rms = lambda z: np.sqrt((z[:14400] ** 2).mean())
files = sorted(glob.glob(A.REF + '*-Snare.wav')); pk = [np.abs(A.load(p)[1][:, 9]).max() for p in files]; order = [int(q) for q in np.argsort(pk)]
pool = {'g': order[0:8], 'N': order[11:18], 'A': order[21:29]}
vel = {'g': '1', 'N': '5', 'A': '10'}
pat = 'A.ggA.g.ggA.gAgg' + 'A.gNA.ggg.A.gAAA'
rec = np.zeros(len(pat) * STEP + N); mod = np.zeros_like(rec); used = []
for s, ch in enumerate(pat):
    if ch == '.': continue
    k = int(rng.choice(pool[ch])); sr, d = A.load(files[k]); r = cut(rs(d[:, 9], sr))
    pos = str(rng.choice(['0.15', '0.3', '0.45'])); c = f"{vel[ch]}_{pos}"
    m = cut(rs(f64(f'target/out/stage7/Q1_{c}_m0.f64') - f64(f'target/out/stage7/Q1_{c}_m1.f64'), 96000))
    m = m * rms(r) / rms(m)
    rec[s * STEP: s * STEP + N] += r; mod[s * STEP: s * STEP + N] += m; used.append((ch, files[k].split('/')[-1][:2], c))
g = max(np.abs(rec).max(), np.abs(mod).max()); rec, mod = rec / g * .8, mod / g * .8
sil = lambda t: np.zeros(int(t * SR))
z = np.concatenate([rec, sil(1.0), mod, sil(1.5), rec, sil(1.0), mod])
b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/groove_test.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
print(round(len(z) / SR, 1), 's', 'clip', round(len(rec) / SR, 1), 's', 'hits', len(used))
print(used[:8])
# 세기별 음색 변화(패턴에 쓴 타격만): 0-100 ms 스펙트럼 중심과 2-10k 비율
def col(z):
    X = np.abs(np.fft.rfft(z[:4800] * 1.0)) ** 2; f = np.fft.rfftfreq(4800, 1 / SR); a = (f >= 60) & (f <= 16000)
    return (f[a] * X[a]).sum() / X[a].sum(), 10 * np.log10(X[(f >= 2000) & (f <= 10000)].sum() / X[a].sum())
for name, src in (('rec', 0), ('model', 1)):
    for ch in 'gNA':
        v = []
        for (c0, fid, c) in used:
            if c0 != ch: continue
            if src == 0:
                p = [q for q in files if q.split('/')[-1].startswith(fid)][0]; sr, d = A.load(p); zz = cut(rs(d[:, 9], sr))
            else: zz = cut(rs(f64(f'target/out/stage7/Q1_{c}_m0.f64') - f64(f'target/out/stage7/Q1_{c}_m1.f64'), 96000))
            v.append(col(zz))
        v = np.array(v); print(name, ch, len(v), 'centroid %.0f Hz' % np.median(v[:, 0]), '2-10k %.1f dB' % np.median(v[:, 1]))
