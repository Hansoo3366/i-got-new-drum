# 정리 5 청취: 같은 연타(2.5 s)를 기본값 / 연구용 프리셋으로 렌더한 WAV를 순서 난수로 일번·이번에 둔다. 인자: 음성 wav 폴더
import sys, struct, json, random
import numpy as np
SR = 48000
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
def say(w):
    v = rd(f'{sys.argv[1]}/{w}.wav'); q = np.where(np.abs(v) > .01)[0]; v = v[q[0]: q[-1] + 1]; return v / np.abs(v).max() * .35
src = {'default': rd('target/out/roll/default_roll.wav'), 'preset': rd('target/out/roll/preset_roll.wav')}
for k in src: src[k] = src[k] / np.sqrt((src[k] ** 2).mean())
o = list(src); random.SystemRandom().shuffle(o); g = max(np.abs(v).max() for v in src.values())
sil = lambda t: np.zeros(int(t * SR)); out = []
for _ in range(2):
    for i, k in enumerate(o): out += [say(str(i + 1)), sil(.4), src[k] / g * .7, sil(.9)]
z = np.concatenate(out); b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/roll_speak.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
json.dump({str(i + 1): k for i, k in enumerate(o)}, open('target/out/hybrid/roll_key.json', 'w')); print(round(len(z) / SR, 1), 's')
