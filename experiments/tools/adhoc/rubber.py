import sys,glob,os,math,struct,numpy as np
sys.path.insert(0,'experiments/tools');sys.dont_write_bytecode=True
import attack_metrics as A
def desc(x,sr):
    x=np.asarray(x,float);i=A.onset(x);x=x[i:]
    def spec(a,b):
        s=x[int(a*sr/1000):int(b*sr/1000)];n=1<<15
        P=abs(np.fft.rfft(s*np.hanning(len(s)),n))**2;f=np.fft.rfftfreq(n,1/sr);m=(f>=60)&(f<12000);return f[m],P[m]
    f,P=spec(0,150);tot=P.sum()
    # 상위 5개 봉우리(±15 Hz)의 에너지 비율
    Q=P.copy();top=0;peaks=[]
    for _ in range(5):
        k=Q.argmax();sel=abs(f-f[k])<=15;top+=P[sel&(Q>0)].sum();peaks.append(round(float(f[k])));Q[abs(f-f[k])<=25]=0
    # 1/3옥타브 12밴드 평탄도(기하평균/산술평균)
    e=[P[(f>=a)&(f<a*2**(1/3))].sum() for a in 100*2**(np.arange(20)/3)]
    flat=math.exp(np.mean(np.log(np.array(e)+1e-30)))/np.mean(e)
    cent=(f*P).sum()/tot
    env=np.convolve(abs(x[:int(.05*sr)]),np.ones(int(.0005*sr))/int(.0005*sr),'same');pk=env.argmax()
    t=lambda q:np.argmax(env>=q*env.max())/sr*1e3
    return dict(top5=100*top/tot,flat=flat,cent=cent,rise=t(.9)-t(.1),tpk=pk/sr*1e3,peaks=sorted(peaks))
def show(n,d): print(f"{n:22} 상위5봉우리 {d['top5']:5.1f}% | 평탄도 {d['flat']:.3f} | 센트로이드 {d['cent']:5.0f} Hz | 상승10-90 {d['rise']:.2f} ms | 피크 {d['tpk']:.1f} ms | {d['peaks']}")
b=open('target/out/snare_roll.wav','rb').read();i=12
while i+8<=len(b):
    k,n=b[i:i+4],struct.unpack('<I',b[i+4:i+8])[0]
    if k==b'data': raw=b[i+8:i+8+n]
    i+=8+n+(n&1)
a=np.frombuffer(raw,np.uint8).reshape(-1,3).astype(np.int32);v=a[:,0]|(a[:,1]<<8)|(a[:,2]<<16);v=np.where(v>=1<<23,v-(1<<24),v)/8388607.
sr=48000;cut=lambda t,d:v[int(t*sr):int((t+d)*sr)]
show("모델 ON 5 m/s(0.1 s)",desc(cut(.1,.33),sr));show("모델 OFF 5 m/s(1.2 s)",desc(cut(1.2,.35),sr))
sp=lambda n:np.frombuffer(open(f'target/out/split/{n}.f64','rb').read(),'<f8')
for n in('on_5_batter','on_5_resonant','off_5_sum'): show("분리 "+n,desc(sp(n),96000))
chan={"녹음 위":9,"녹음 아래":8,"녹음 OHL":5,"녹음 OHR":6}
R={c:[] for c in chan}
for p in sorted(glob.glob(A.REF+'*-Snare.wav')):
    s,x=A.load(p)
    for c,k in chan.items(): R[c].append(desc(x[:,k],s))
for c in chan:
    show(c+" 중앙값(29)",{k:(float(np.median([r[k] for r in R[c]])) if k!='peaks' else R[c][14]['peaks']) for k in R[c][0]})
    print("      범위 상위5 %.0f–%.0f%%, 평탄도 %.3f–%.3f"%(min(r['top5'] for r in R[c]),max(r['top5'] for r in R[c]),min(r['flat'] for r in R[c]),max(r['flat'] for r in R[c])))
