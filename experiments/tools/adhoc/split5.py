# 윗막/아랫막의 축상 1 m 음압을 따로 잰다(사후, 참고). 입력 target/out/split5 (adhoc/rust/split5.rs), 15조건 중앙값
import sys, glob
import numpy as np
sys.path.insert(0, 'experiments/tools'); sys.dont_write_bytecode = True
import stage3_report as S3
M, T = S3.M, S3.T
f = lambda n, t, v, r: np.frombuffer(open(f'target/out/split5/{n}_{v}_{r}_{t}.f64', 'rb').read(), '<f8')
print('0-100 ms 대역 dB(60-16k 대비) 125-250/250-500/500-1k/1-2k/2-4k/4-8k | body_mid | f_peak | hf_drop')
for n in ('base', 'L', 'offL'):
    for nm, g in (('합', lambda v, r: f(n, 'b', v, r) + f(n, 'r', v, r)), ('윗막만', lambda v, r: f(n, 'b', v, r)), ('아랫막만', lambda v, r: f(n, 'r', v, r)), ('차', lambda v, r: f(n, 'b', v, r) - f(n, 'r', v, r))):
        X = [g(v, r) for v, r in T.CONDS]
        m = np.median([M.measure(x, 96000) for x in X], 0)
        print(f'{n:5s} {nm:5s}', np.round(np.median([S3.bands(x, 96000) for x in X], 0), 1), '|', round(m[1], 1), '|', round(m[0]), '|', round(m[3], 1))
    a, b = [np.median([10 * np.log10((M.bandpass(f(n, t, v, r), 96000, 125, 500)[: 9600] ** 2).mean()) for v, r in T.CONDS]) for t in ('b', 'r')]
    print(f'      125-500 Hz 크기: 아랫막이 윗막보다 {b - a:+.1f} dB')
