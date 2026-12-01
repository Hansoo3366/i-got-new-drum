"""G1 정리 1 채점(experiments/log.md "정리 1"). 실행: python3 -I experiments/tools/ablate_score.py <18자리 답(0–3)>"""
import json, sys

key = json.load(open("target/out/hybrid/ablate_key.json"))
a = [int(c) for c in sys.argv[1]]
assert len(a) == len(key) == 18 and all(0 <= q <= 3 for q in a)
hit = {}
for k, q in zip(key, a):
    hit.setdefault(k["var"], []).append(q == k["odd"])
for n, h in hit.items():
    s = sum(h)
    print(f"{n:4s} 맞음 {s}/3 ->", "대조 " + ("통과" if s >= 2 else "실패: 전체를 버린다") if n == "C" else "구별 못 함(뺀다)" if s <= 1 else "불확실(남긴다)" if s == 2 else "구별함(남긴다)")
