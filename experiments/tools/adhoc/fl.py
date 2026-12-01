import sys, glob, struct, os
import numpy as np
R="./"
sys.path.insert(0,R+"experiments/tools"); sys.dont_write_bytecode=True
import drum_metrics as D, attack_metrics as A
f64=lambda p: np.frombuffer(open(p,"rb").read(),"<f8")
files=sorted(glob.glob(A.REF+"*-Snare.wav")); pk=[]
for p in files:
    sr,x=A.load(p); pk.append(np.abs(x[:,9]).max())
order=np.argsort(pk)
def lev(x,sr,lo,hi,wins):
    o=A.onset(x); pre=x[:max(o-int(0.003*sr),0)]; x=x[o:]; y=D.bandpass(x,sr,lo,hi); k=lambda ms:int(ms*sr/1e3)
    out=[10*np.log10((y[k(a):k(b)]**2).mean()+1e-300) for a,b in wins]
    if len(pre)>k(5): out.append(10*np.log10((D.bandpass(pre,sr,lo,hi)**2).mean()+1e-300))
    else: out.append(np.nan)
    return out,o/sr*1e3
W=[(0,20),(80,100),(180,200),(380,400),(700,800)]
for name,idx in [("여린 10타",order[:10]),("가운데 9타",order[10:19]),("센 10타",order[-10:])]:
    for c,ch in [("위",9),("아래",8)]:
        L=[]; on=[]
        for i in idx:
            sr,x=A.load(files[i]); l,o=lev(x[:,ch],sr,2000,10000,W); L.append(l); on.append(o)
        L=np.array(L); m=np.nanmedian(L,0)
        print(f"{name} {c}: 2-10k dBFS 0-20 {m[0]:6.1f} | 80-100 {m[1]:6.1f} | 180-200 {m[2]:6.1f} | 380-400 {m[3]:6.1f} | 700-800 {m[4]:6.1f} | 온셋 전 {m[5]:6.1f} (온셋 {np.median(on):.1f} ms)")
