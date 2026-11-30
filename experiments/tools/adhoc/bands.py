import sys,glob,math,numpy as np
sys.path.insert(0,'experiments/tools');sys.dont_write_bytecode=True
import attack_metrics as A
BD=[(60,125),(125,250),(250,500),(500,1000),(1000,2000),(2000,4000),(4000,8000),(8000,16000)]
def band(x,sr,a,b):
    N=1<<int(math.ceil(math.log2(2*len(x))));X=np.fft.rfft(x,N);f=np.fft.rfftfreq(N,1/sr);X[(f<a)|(f>=b)]=0
    return np.fft.irfft(X,N)[:len(x)]
def meas(x,sr):
    x=np.asarray(x,float);x=x[A.onset(x):][:int(.4*sr)]
    L=[];D=[]
    for a,b in BD:
        e=band(x,sr,a,b)**2
        L.append(e[:int(.1*sr)].sum())
        s=lambda p,q:10*math.log10(e[int(p*sr):int(q*sr)].mean()+1e-30)
        D.append((s(.0,.02)-s(.08,.1)))   # 0-20 ms → 80-100 ms 감소 dB
    L=10*np.log10(np.array(L)/sum(L)+1e-12)
    return np.r_[L,D]
print("band 0-100ms 상대 에너지 dB | 0-20→80-100 ms 감소 dB :",BD)
def show(n,m): print(f"{n:14}"," ".join(f"{v:6.1f}" for v in m[:8]),"|"," ".join(f"{v:6.1f}" for v in m[8:]))
for n in('A0_off','A3_off','A0_on','A2_on','A3_on'): show(n,meas(np.frombuffer(open(f'target/out/air/listen_{n}.f64','rb').read(),'<f8'),96000))
for c,k in(("rec top",9),("rec bottom",8),("rec OHL",5),("rec OHR",6)):
    R=[]
    for p in sorted(glob.glob(A.REF+'*-Snare.wav')):
        sr,x=A.load(p);R.append(meas(x[:,k],sr))
    show(c,np.median(R,0))
