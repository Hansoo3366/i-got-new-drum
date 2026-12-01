import sys, glob, re
import numpy as np
R="./"
sys.path.insert(0,R+"experiments/tools"); sys.dont_write_bytecode=True
import drum_metrics as D, attack_metrics as A
f64=lambda p: np.frombuffer(open(p,"rb").read(),"<f8")
rec=D.recordings()
print("녹음: lf_drop - hf_drop (잡음이 몸통보다 덜 줄어든 양), 중앙값 [10%, 90%]")
for c,v in rec.items():
    g=v[:,2]-v[:,3]; print(f"  {c:4s} {np.median(g):5.1f} [{np.percentile(g,10):5.1f}, {np.percentile(g,90):5.1f}]   lf {np.median(v[:,2]):.1f} hf {np.median(v[:,3]):.1f}")
# 녹음의 세기 의존: 여린 10타 대 센 10타
pk=[]; 
for p in sorted(glob.glob(A.REF+"*-Snare.wav")):
    sr,x=A.load(p); pk.append(np.abs(x[:,9]).max())
order=np.argsort(pk); files=sorted(glob.glob(A.REF+"*-Snare.wav"))
def recsub(idx,ch):
    out=[]
    for i in idx:
        sr,x=A.load(files[i]); out.append(D.measure(x[:,ch],sr))
    return np.median(np.array(out),0)
for c,ch in [("위",9),("아래",8)]:
    lo=recsub(order[:10],ch); hi=recsub(order[-10:],ch)
    print(f"  {c} 여린10타 {np.round(lo,1)}  센10타 {np.round(hi,1)}  피크비 {pk[order[-5]]/pk[order[5]]:.1f}")
print()
print("모델 ON: 15조건, lf_drop - hf_drop 중앙값 [최소, 최대] / 속도별 중앙값")
for cfg,pat in [("A0","A0_on_{v}_{r}"),("A2","A2_on_{v}_{r}"),("C4","C4_longon_{v}_{r}"),("C8","C8_longon_{v}_{r}")]:
    rows={}
    for v in (1,5,10):
        for r in ("0","0.15","0.3","0.45","0.6"):
            x=f64(R+"target/out/cheap_air/"+pat.format(v=v,r=r)+".f64"); rows[(v,r)]=D.measure(x,96000)
    M=np.array(list(rows.values())); g=M[:,2]-M[:,3]
    byv=[np.median([rows[(v,r)][2]-rows[(v,r)][3] for r in ("0","0.15","0.3","0.45","0.6")]) for v in (1,5,10)]
    hfv=[np.median([rows[(v,r)][3] for r in ("0","0.15","0.3","0.45","0.6")]) for v in (1,5,10)]
    print(f"  {cfg}: {np.median(g):5.1f} [{g.min():5.1f}, {g.max():5.1f}]  1/5/10 m/s: {np.round(byv,1)}  hf_drop 1/5/10: {np.round(hfv,1)}  중앙값 {np.round(np.median(M,0),2)}")
print()
# 500-1000 Hz가 언제 생기나: C4 ON 대 OFF, 5 m/s r0.3
def band_t(x,lo,hi,a,b,sr=96000):
    x=x[A.onset(x):]; y=D.bandpass(x[:int(0.15*sr)],sr,lo,hi); return 10*np.log10((y[int(a*sr/1e3):int(b*sr/1e3)]**2).sum()+1e-300)
on=f64(R+"target/out/cheap_air/C4_longon_5_0.3.f64"); off=f64(R+"target/out/cheap_air/C4_off_5_0.3.f64")
ref=band_t(off,60,12000,0,100)
for name,x in [("C4 OFF",off),("C4 ON",on)]:
    print(name, "500-1k 에너지(OFF 전체 대비 dB) 0-5 / 5-15 / 15-40 / 40-100 ms:", " ".join(f"{band_t(x,500,1000,a,b)-ref:6.1f}" for a,b in [(0,5),(5,15),(15,40),(40,100)]),
          " | 125-250:", " ".join(f"{band_t(x,125,250,a,b)-ref:6.1f}" for a,b in [(0,5),(5,15),(15,40),(40,100)]))
hy_sr=48000
