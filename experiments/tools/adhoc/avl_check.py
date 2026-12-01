# AVL 스네어 파일의 상태(길이, 최대값, 온셋, 끝의 꼬리)를 본다. 입력 reference-data/avl/wav (afconvert로 바꾼 16-bit mono)
import sys, glob, struct
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import attack_metrics as A
def rd(p):
    b = open(p, 'rb').read(); i = 12; sr = 0
    while i + 8 <= len(b):
        n = struct.unpack('<I', b[i + 4: i + 8])[0]
        if b[i: i + 4] == b'fmt ': sr = struct.unpack('<I', b[i + 12: i + 16])[0]
        if b[i: i + 4] == b'data': return sr, np.frombuffer(b[i + 8: i + 8 + n - n % 2], '<i2') / 32767.0
        i += 8 + n + n % 2
for p in sorted(glob.glob('reference-data/avl/wav/*.wav')):
    sr, x = rd(p); o = A.onset(x); e = lambda a, b: 20 * np.log10(np.sqrt((x[int(o + a * sr / 1e3): int(o + b * sr / 1e3)] ** 2).mean()) + 1e-9)
    last = np.nonzero(np.abs(x) > 1 / 32767)[0][-1]
    print(p.split('/')[-1], sr, f'길이 {len(x)/sr*1e3:.0f} ms 온셋 {o/sr*1e3:.1f} 최대 {np.abs(x).max():.2f} 마지막 비영 {last/sr*1e3:.0f} ms | RMS dB 0-20/100-120/300-320/끝 20:', *(f'{v:.0f}' for v in (e(0, 20), e(100, 120), e(300, 320), e((len(x) - o) / sr * 1e3 - 20, (len(x) - o) / sr * 1e3))))
