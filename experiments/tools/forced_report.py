"""힘 대입 결과(experiments/log.md "G1 힘 대입"). 실행: python3 -I experiments/tools/forced_report.py"""
import os, sys
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import attack_metrics as A

A.SPLIT = A.ROOT + "/target/out/forced/"
for n in ("F0", "F1", "F2", "F3", "F4", "F5a", "F5b"):
    if not os.path.exists(A.SPLIT + n + "_force.f64"):
        continue
    f = A.f64(n + "_force"); idx = np.nonzero(f > 0)[0]
    F = np.abs(np.fft.rfft(f, 1 << 17)) ** 2; fr = np.fft.rfftfreq(1 << 17, 1 / 96000)
    share = 100 * F[(fr >= 2e3) & (fr < 1e4)].sum() / F[(fr >= 60) & (fr < 12e3)].sum()
    print(f"{n} 힘: 접촉 {(idx[-1] - idx[0] + 1) / 96:.2f} ms, 피크 {f.max():.1f} N, 2-10k {share:.3f}%")
    for on in ("on", "off"):
        for part in ("batter", "resonant"):
            m = A.metrics(A.f64(f"{n}_{on}_{part}"), 96000)
            A.show(f"  {on} {part}", m)
