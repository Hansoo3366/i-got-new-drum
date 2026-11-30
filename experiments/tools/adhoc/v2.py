import sys,numpy as np
sys.path.insert(0,'experiments/tools');sys.dont_write_bytecode=True
import drum_metrics as M
D='target/out/cheap_air/';C=[(v,r) for v in("1","5","10") for r in("0","0.15","0.3","0.45","0.6")]
rd=lambda n,t,v,r:np.frombuffer(open(f"{D}{n}_{t}_{v}_{r}.f64","rb").read(),"<f8")
def ok(a,b): return all(any(abs(q/p-1)<=.1 for q in b) for p in a)
for lab,kw in(("느슨(후보 12개,-40dB)",dict(count=12,floor_db=-40)),("엄격(후보 3개,-20dB)",{})):
    for cand in("B4","A0"):
        print(lab,cand,sum(ok(M.peaks(rd("A2","off",v,r),96000),M.peaks(rd(cand,"off",v,r),96000,**kw)) for v,r in C),"/15")
print("가장 큰 봉우리 하나만(10%):",{c:sum(abs(M.peaks(rd("A2","off",v,r),96000)[0]/M.peaks(rd(c,"off",v,r),96000)[0]-1)<=.1 for v,r in C) for c in("B4","A0")})
for v,r in C[5:10]:
    print(v,r,"A2",np.round(M.peaks(rd("A2","off",v,r),96000)),"B4",np.round(M.peaks(rd("B4","off",v,r),96000)),"A0",np.round(M.peaks(rd("A0","off",v,r),96000)))
