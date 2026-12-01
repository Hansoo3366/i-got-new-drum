# ab_test.wav의 다섯 소리 앞에 번호 음성을 붙인다(순서·정답은 건드리지 않음). 인자: 음성 wav 폴더
import sys, struct
import numpy as np
SR = 48000
def rd(p):
    b = open(p, 'rb').read(); i = 12
    while i + 8 <= len(b):
        n = struct.unpack('<I', b[i + 4: i + 8])[0]
        if b[i: i + 4] == b'fmt ': assert struct.unpack('<HHIIHH', b[i + 8: i + 24])[1:3] == (1, SR)
        if b[i: i + 4] == b'data': return np.frombuffer(b[i + 8: i + 8 + n - n % 2], '<i2') / 32767.0
        i += 8 + n + n % 2
x = rd('target/out/hybrid/ab_test.wav'); seg = int(0.9 * SR); clip = int(0.4 * SR)
sil = lambda s: np.zeros(int(s * SR)); out = []
for i in range(5):
    c = x[i * seg: i * seg + clip]; v = rd(f'{sys.argv[1]}/{i + 1}.wav'); w = np.where(np.abs(v) > 0.01)[0]; v = v[w[0]: w[-1] + 1]
    v = v / np.abs(v).max() * 0.35
    out += [v, sil(.4), c, sil(.6), c, sil(1.0)]
z = np.concatenate(out); b = (z * 32767).astype('<i2').tobytes()
open('target/out/hybrid/ab_speak.wav', 'wb').write(b'RIFF' + struct.pack('<I', 36 + len(b)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, SR, 2 * SR, 2, 16) + b'data' + struct.pack('<I', len(b)) + b)
print(round(len(z) / SR, 1), 's, peak', round(float(np.abs(z).max()), 2))
