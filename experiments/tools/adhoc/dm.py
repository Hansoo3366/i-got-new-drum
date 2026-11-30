import sys,glob,math,numpy as np
sys.path.insert(0,'experiments/tools');sys.dont_write_bytecode=True
import attack_metrics as A
def spec(s,sr,hann):
    n=1<<17;w=np.hanning(len(s)) if hann else 1
    return np.fft.rfftfreq(n,1/sr),abs(np.fft.rfft(s*w,n))**2
def band(x,sr,a,b):
    n=1<<int(math.ceil(math.log2(2*len(x))));X=np.fft.rfft(x,n);f=np.fft.rfftfreq(n,1/sr);X[(f<a)|(f>=b)]=0
    return np.fft.irfft(X,n)[:len(x)]
def M(x,sr,hann):
    x=np.asarray(x,float);x=x[A.onset(x):];k=lambda ms:int(ms*sr/1e3)
    f,P=spec(x[:k(150)],sr,hann);m=(f>=60)&(f<=800);fp=f[m][P[m].argmax()]
    f,P=spec(x[:k(100)],sr,hann);e=lambda a,b:P[(f>=a)&(f<b)].sum();bm=10*math.log10(e(125,250)/e(500,1000))
    def drop(a,b):
        y=band(x[:k(400)],sr,a,b);z=lambda p,q:(y[k(p):k(q)]**2).mean();return 10*math.log10(z(0,20)/z(80,100))
    return [fp,bm,drop(100,500),drop(2000,10000),abs(x[:k(60)]).max()/abs(x[:k(3)]).max()]
sp=lambda n,D='split':np.frombuffer(open(f'target/out/{D}/{n}.f64','rb').read(),'<f8')
for hann in(0,1):
    print("Hann" if hann else "rect",'f_peak body_mid lf_drop hf_drop Q1')
    for nm,x in(("on_5 split",sp('on_5_sum')),("off_5 split",sp('off_5_sum')),("A0_on listen",sp('listen_A0_on','air')),("A3_off listen",sp('listen_A3_off','air')),("A2_on listen",sp('listen_A2_on','air'))):
        print(f"  {nm:14}",np.round(M(x,96000,hann),2))
    for c,k in(("top",9),("bot",8),("OHL",5),("OHR",6)):
        R=[]
        for p in glob.glob(A.REF+'*-Snare.wav'):
            sr,x=A.load(p);R.append(M(x[:,k],sr,hann))
        R=np.array(R);print(f"  rec {c:5} med",np.round(np.median(R,0),2),"min",np.round(R.min(0),1),"max",np.round(R.max(0),1))
print("wire_init 24조합(5 m/s) body_mid:")
v=[]
for d in("0","0.2","0.5","1"):
    for s in("0","30","100"):
        for t in("0","0.2"):
            x=sp(f"v5_d{d}_s{s}_t{t}_batter",'wire_init')+sp(f"v5_d{d}_s{s}_t{t}_resonant",'wire_init')
            v.append((d,s,t)+tuple(round(float(q),1) for q in M(x,96000,0)))
print(" rect body_mid range",min(q[4] for q in v),max(q[4] for q in v))
print([q for q in v if q[0]=='0' and q[1]=='30'])
print(len(x)/96,"ms per wire_init clip")
