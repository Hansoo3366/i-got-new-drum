import sys,numpy as np
sys.path.insert(0,'experiments/tools');sys.dont_write_bytecode=True
import attack_metrics as A
rd=lambda p:np.frombuffer(open(p,'rb').read(),'<f8')
def an(x,sr,name):
    x=np.asarray(x,float);x=x[A.onset(x):][:int(.48*sr)]
    N=1<<17
    def P(a,b):
        s=x[int(a*sr):int(b*sr)];return abs(np.fft.rfft(s*np.hanning(len(s)),N))**2
    f=np.fft.rfftfreq(N,1/sr);e,l=P(.0,.06),P(.2,.4)
    Q=l.copy();pk=[]
    for _ in range(6):
        m=(f>60)&(f<12000);i=np.where(m)[0][Q[m].argmax()];pk.append(f[i]);Q[abs(f-f[i])<20]=0
    tot=lambda a,b:(x[int(a*sr):int(b*sr)]**2).mean()
    r=[10*np.log10(tot(a,b)/tot(0,.06)) for a,b in((.06,.1),(.1,.2),(.2,.3),(.3,.45))]
    # 늦은 구간의 1초 감쇠율: 200-300 vs 300-450
    top=[int(round(p)) for p in pk[:4]];sh=sum(l[(abs(f-p)<15)].sum() for p in pk[:4])/l[(f>60)].sum()
    print(f"{name:16} 수준(0-60ms 대비) 60-100/100-200/200-300/300-450 ms: "+" ".join(f"{v:6.1f}" for v in r)+f" dB | 200-400 ms 큰 봉우리 {top} Hz, 상위4 점유 {100*sh:.0f}%")
    for p in pk[:4]:
        g=lambda a,b:abs(np.sum(x[int(a*sr):int(b*sr)]*np.exp(-2j*np.pi*p*np.arange(int(b*sr)-int(a*sr))/sr)*np.hanning(int(b*sr)-int(a*sr))))
        print(f"      {p:7.1f} Hz: 100→300 ms {20*np.log10(g(.06,.16)/g(.26,.36)+1e-12):.1f} dB 감소 (T60 ≈ {60/max(20*np.log10(g(.06,.16)/g(.26,.36))/.2,1e-6):.2f} s)")
an(rd('target/out/cheap_air/listen_A0.f64'),96000,"② A0(이전)")
an(rd('target/out/cheap_air/listen_B4.f64'),96000,"③ B4(후보)")
an(rd('target/out/air/listen_A2_on.f64'),96000,"A2(정밀)")
an(rd('target/out/air/listen_A3_on.f64'),96000,"A3")
sr,x=A.load(A.REF+'16-Snare.wav');an(x[:,9],sr,"① 녹음 위 16")
