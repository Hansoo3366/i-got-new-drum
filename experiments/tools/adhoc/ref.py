import sys,glob,numpy as np
sys.path.insert(0,'experiments/tools');sys.dont_write_bytecode=True
import attack_metrics as A
W=[(0,3),(3,6),(6,9),(9,12),(12,15),(15,20),(20,25),(25,30),(30,40),(40,60)]
for c,k in(("top",9),("bot",8),("OHL",5),("OHR",6)):
    R=[]
    for p in sorted(glob.glob(A.REF+'*-Snare.wav')):
        sr,x=A.load(p);x=np.asarray(x[:,k],float);x=abs(x[A.onset(x):]);f=lambda a,b:x[int(a*sr/1e3):int(b*sr/1e3)].max()
        # 첫 극대: 온셋 뒤 3 ms까지
        R.append([f(0,60)/f(0,3),f(6,60)/f(0,6)]+[f(a,b)/f(0,60) for a,b in W])
    R=np.array(R)
    print(c,"Q1 pk(0-60)/pk(0-3) med %.2f p90 %.2f max %.2f | pk(6-60)/pk(0-6) med %.2f p90 %.2f max %.2f"%(np.median(R[:,0]),np.percentile(R[:,0],90),R[:,0].max(),np.median(R[:,1]),np.percentile(R[:,1],90),R[:,1].max())," windows/max",np.round(np.median(R[:,2:],0),2))
