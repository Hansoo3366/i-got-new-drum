import numpy as np,math
D='target/out/revival/';SR=96000;k=lambda m:int(m*SR/1e3)
rd=lambda n:np.frombuffer(open(D+n+'.f64','rb').read(),'<f8')
C=[(v,r) for v in("1","5","10") for r in("0","0.15","0.3","0.45","0.6")]
B=[(0,3),(3,6),(6,9),(9,12),(12,15),(15,20),(20,25),(25,30),(30,40),(40,60)]
print("설정 | OFF 대비 최대음압(중앙, 배) | 최대 시각 중앙 ms (범위) | OFF 같은 조건 최대 대비 창별 최대(중앙): "+" ".join(f"{a}-{b}" for a,b in B))
for n in "off base T2.5 T6 T7 T8 T9 T10 T12 T14 T16 T20 mu1.5 mu6 s60 s180 s540 hf1e-2 ei1.4e-4 chi1".split():
    R=[];T=[];W=[]
    for v,r in C:
        x=rd(f"{n}_{v}_{r}_sum");o=rd(f"off_{v}_{r}_sum");i=int(np.argmax(abs(x)>.02*abs(x).max()));x=x[i:]
        m=abs(o).max();R.append(abs(x).max()/m);T.append(abs(x[:k(60)]).argmax()/SR*1e3);W.append([abs(x[k(a):k(b)]).max()/m for a,b in B])
    print(f"{n:9}| {np.median(R):5.2f} | {np.median(T):5.1f} ({min(T):.1f}-{max(T):.1f}) | "+" ".join(f"{q:5.2f}" for q in np.median(W,0)))
