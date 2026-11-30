"""S1(이론)과 S2(접촉 시간) 검사. 실행: python3 -I experiments/tools/split_checks.py"""
import math, os, sys
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import attack_metrics as A

sr = 96000; rho_air = 1.2041; c = 343.2; r = 1.0; sigma = 0.353
print("## S1: 윗막 단독 음압 vs ρF/(2πrσ), 도달 뒤 0–1.3 ms")
for v in ("1", "5", "10"):
    p = A.f64(f"off_{v}_batter"); f = A.f64(f"off_{v}_force")
    pred = rho_air / (2 * math.pi * r * sigma) * f
    n = int(0.0013 * sr)
    # 예측은 힘의 시각 그대로이므로 1 m 지연만큼 옮긴다
    d = r / c * sr; i = np.arange(0, n)
    shift = np.interp(i, np.arange(len(pred)) + d, np.r_[pred, np.zeros(1)][: len(pred)], left=0.0) if False else None
    t0 = int(math.ceil(d))
    seg = p[t0 : t0 + n]; x = np.arange(n) + t0 - d
    pr = np.interp(x, np.arange(len(pred)), pred)
    sign = np.sign((seg * pr).sum())
    rms = np.sqrt(((seg - sign * pr) ** 2).mean()) / np.abs(seg).max()
    hs = A.bandpass(p[t0 : t0 + n], sr, 2e3, 1e4); hp = A.bandpass(pr, sr, 2e3, 1e4)
    print(f"{v} m/s: 피크 {np.abs(seg).max():.3f} 예측피크 {np.abs(pr).max():.3f} | rms차 {100 * rms:.1f}% (합격 ≤10) | 2-10k {10 * math.log10((hs ** 2).sum() / (hp ** 2).sum()):+.1f} dB (합격 ±3)")
print("\n## S2: 접촉 시간")
k = 2 * math.pi * 3000 / math.log(0.1778 * (1 - 0.09) / 0.003)
for m in (17000, 5000, 1000, 200):
    f = A.f64(f"mass_{m}mg_force"); idx = np.nonzero(f > 0)[0]
    first = idx[0]; gap = np.nonzero(np.diff(idx) > 1)[0]
    seg_end = idx[gap[0]] if len(gap) else idx[-1]
    th = math.pi * math.sqrt(m * 1e-6 / k) * 1e3
    tot = (idx[-1] - first + 1) / sr * 1e3; first_seg = (seg_end - first + 1) / sr * 1e3
    print(f"{m / 1000:g} g: 첫 구간 {first_seg:.2f} ms, 전체 {tot:.2f} ms, 이론 {th:.2f} ms → 차 {100 * (first_seg / th - 1):+.0f}% (합격 ±15%)")
