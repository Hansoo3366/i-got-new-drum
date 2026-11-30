import sys,glob,numpy as np
sys.path.insert(0,'experiments/tools');sys.dont_write_bytecode=True
import attack_metrics as A
W=[(0,3),(3,6),(6,9),(9,12),(12,15),(15,20),(20,25),(25,30),(30,40),(40,60)]
def prof(x,sr):
    x=np.asarray(x,float);x=x[A.onset(x):]
    r=np.array([np.sqrt((x[int(a*sr/1e3):int(b*sr/1e3)]**2).mean()) for a,b in W]);pk=lambda a,b:abs(x[int(a*sr/1e3):int(b*sr/1e3)]).max()
    return 20*np.log10(r/r.max()),pk(12,40)/pk(0,12),pk(5,20)/pk(0,3),1e3*abs(x[:int(.06*sr)]).argmax()/sr
sp=lambda n:np.frombuffer(open(f'target/out/split/{n}.f64','rb').read(),'<f8')
print("창(ms) "+" ".join(f"{a}-{b}".rjust(6) for a,b in W)+" | 늦은피크(12-40)/이른피크(0-12) | 옛 C식 | 최대 시각")
def show(n,p): print(f"{n:16}"+" ".join(f"{v:6.1f}" for v in p[0])+f" | {p[1]:.2f} | {p[2]:.2f} | {p[3]:.1f} ms")
for n in('on_1_sum','on_5_sum','on_10_sum','on_5_batter','on_5_resonant','off_5_sum'): show(n,prof(sp(n),96000))
for c,k in(("녹음 위",9),("녹음 아래",8),("녹음 OHL",5),("녹음 OHR",6)):
    R=[]
    for p in sorted(glob.glob(A.REF+'*-Snare.wav')):
        s,x=A.load(p);R.append(prof(x[:,k],s))
    show(c+" 중앙값",(np.median([r[0] for r in R],0),np.median([r[1] for r in R]),np.median([r[2] for r in R]),np.median([r[3] for r in R])))
    late=[r[1] for r in R];tp=[r[3] for r in R]
    print(f"     늦은/이른 범위 {min(late):.2f}–{max(late):.2f}, 1보다 큰 타격 {sum(l>1 for l in late)}/29 | 최대 시각 {min(tp):.1f}–{max(tp):.1f} ms, 12 ms 뒤인 타격 {sum(t>12 for t in tp)}/29")
