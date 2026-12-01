"""G1 7단계 나의 음높이 정렬(experiments/log.md "7단계 나"). 실행: python3 -I experiments/tools/stage7_tune.py <g1_stage7 실행 파일>
윗마이크 f_peak만 보고 두 막 장력의 배수 s를 할선법으로 찾은 뒤 15조건을 렌더한다."""
import os, subprocess, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import drum_metrics as M

TARGET, TOL, LIMIT = 192.8, 1.0, 6
D = M.A.ROOT + "/target/out/"


def peak(path):
    return float(M.measure(np.frombuffer(open(path, "rb").read(), "<f8")[: int(0.16 * 96000)], 96000)[0])


def probe(s):
    subprocess.run([sys.argv[1], "probe", repr(s)], check=True, capture_output=True, cwd=M.A.ROOT)
    return peak(f"{D}stage7/probe_{s!r}_m0.f64")


pts = [(1.0, peak(D + "stage6/P1_5_0.3_m0.f64"))]
print(f"s 1.0 (6단계): {pts[0][1]:.2f} Hz", flush=True)
s = round((TARGET / pts[0][1]) ** 2, 4)
for n in range(LIMIT):
    f = probe(s)
    pts.append((s, f))
    print(f"s {s}: {f:.2f} Hz", flush=True)
    if abs(f - TARGET) <= TOL:
        break
    (s0, f0), (s1, f1) = pts[-2], pts[-1]
    if f1 == f0:
        print("f_peak이 움직이지 않아 멈춤"); sys.exit(1)
    s = round(float(s1 + (TARGET - f1) * (s1 - s0) / (f1 - f0)), 4)
else:
    print("실패: 6번 안에 맞추지 못함"); sys.exit(1)
open(D + "stage7/scale.txt", "w").write(repr(s))
print("고른 s", s, flush=True)
print(subprocess.run([sys.argv[1], "run", repr(s)], check=True, capture_output=True, text=True, cwd=M.A.ROOT).stdout)
