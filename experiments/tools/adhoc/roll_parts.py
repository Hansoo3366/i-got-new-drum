# 프리셋 연타를 세 토막으로 나눠 번호 음성을 붙인다(이상한 소리의 위치 찾기). 인자: 음성 wav 폴더
import sys, struct
import numpy as np
SR = 48000
exec(open('experiments/tools/adhoc/roll_speak.py').read().split("def say(w):")[0].split("SR = 48000")[1])
def say(w):
    v = rd(f'{sys.argv[1]}/{w}.wav'); q = np.where(np.abs(v) > .01)[0]; v = v[q[0]: q[-1] + 1]; return v / np.abs(v).max() * .35
x = rd('target/out/roll/preset_roll.wav'); x = x / np.abs(x).max() * .7
parts = [(0.0, 0.85), (0.85, 1.55), (1.55, 2.5)]; sil = lambda t: np.zeros(int(t * SR)); out = []
for _ in range(2):
    for i, (a, b) in enumerate(parts):
        z = x[int(a * SR): int(b * SR)].copy(); f = int(.01 * SR); z[:f] *= np.linspace(0, 1, f); z[-f:] *= np.linspace(1, 0, f)
        out += [say(str(i + 1)), sil(.4), z, sil(.9)]
z = np.concatenate(out); b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/roll_parts.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
print(round(len(z) / SR, 1), 's')
