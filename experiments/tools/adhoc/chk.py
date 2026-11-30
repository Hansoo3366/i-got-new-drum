import numpy as np
k=lambda m:int(round(m*96))
C=[(v,r) for v in("1","5","10") for r in("0","0.15","0.3","0.45","0.6")]
def cut(D,n):
    x=np.frombuffer(open(D+n+'_sum.f64','rb').read(),'<f8');i=int(np.argmax(abs(x)>.02*abs(x).max()));return i,x[i:]
pk=lambda x,a,b:abs(x[k(a):k(b)]).max()
for lab,D,on,off in(("base","target/out/revival/","base","off"),("A0","target/out/air/","A0_on","A0_off"),("A2","target/out/air/","A2_on","A2_off"),("A3","target/out/air/","A3_on","A3_off")):
    print(lab)
    for v,r in C:
        i,x=cut(D,f"{on}_{v}_{r}");j,o=cut(D,f"{off}_{v}_{r}")
        print(f"  {v:>2} {r:4} onset {i/96:.2f}/{j/96:.2f} ms | ON 0-3 {pk(x,0,3):7.2f} 0-6 {pk(x,0,6):7.2f} max {abs(x).max():7.2f} @ {abs(x).argmax()/96:5.1f} ms | OFF 0-3 {pk(o,0,3):7.2f} max {abs(o).max():7.2f} | Q1 {pk(x,0,60)/pk(x,0,3):.2f} Q6 {pk(x,6,60)/pk(x,0,6):.2f}")
    W=[(0,3),(3,6),(6,9),(9,12),(12,15),(15,20),(20,25),(25,30),(30,40),(40,60)]
    print("  창별 피크/OFF최대 중앙:"," ".join("%.2f"%np.median([pk(cut(D,f"{on}_{v}_{r}")[1],a,b)/abs(cut(D,f"{off}_{v}_{r}")[1]).max() for v,r in C]) for a,b in W))
