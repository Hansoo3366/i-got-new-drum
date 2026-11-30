import numpy as np
D='target/out/revival/';rd=lambda n:np.frombuffer(open(D+n+'.f64','rb').read(),'<f8')
names="base s60 s180 s540 hf1e-3 hf1e-2 ei5e-5 ei1.4e-4 chi0.1 chi1 T2.5 T6 T7 T8 T9 T10 T12 T14 T16 T20 mu1.5 mu6".split()
print(len(names),"settings incl base")
C=[(v,r) for v in("1","5","10") for r in("0","0.15","0.3","0.45","0.6")]
for n in names:
    q=[abs(rd(f"{n}_{v}_{r}_sum")).max()/abs(rd(f"off_{v}_{r}_sum")).max() for v,r in C]
    print(n,sum(x>1.2 for x in q),"/15 >1.2x, min %.2f max %.2f"%(min(q),max(q)))
