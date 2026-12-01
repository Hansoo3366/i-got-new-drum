import sys, glob, struct, os, re
import numpy as np
R="./"
sys.path.insert(0,R+"experiments/tools"); sys.dont_write_bytecode=True
import drum_metrics as D, attack_metrics as A
f64=lambda p: np.frombuffer(open(p,"rb").read(),"<f8")
# (가) 기존 wire_init 24조합의 세기 의존 (균일 공동, 0.15 s)
print("wire_init: hf_drop 1/5/10 m/s, lf-hf 1/5/10")
rows=[]
for p in sorted(glob.glob(R+"target/out/wire_init/v5_*_batter.f64")):
    tag=re.search(r"v5_(.*)_batter",p).group(1); h=[]; g=[]
    for v in (1,5,10):
        q=p.replace("v5_",f"v{v}_"); m=D.measure(f64(q)+f64(q.replace("batter","resonant")),96000); h.append(m[3]); g.append(m[2]-m[3])
    rows.append((tag,h,g))
for tag,h,g in sorted(rows,key=lambda r:r[1][2]-r[1][0],reverse=True)[:6]+[r for r in rows if r[0]=="d0_s0_t0"]:
    print(f"  {tag:16s} hf_drop {np.round(h,1)}  lf-hf {np.round(g,1)}")
print("  녹음(위): 여린 4.5 / 센 16.9, 녹음(아래): 2.7 / 10.7")
# (나) 청취 파일
SR=48000; N=int(0.6*SR); t=np.arange(N)/SR
def resample(x,sr):
    n=int(round(len(x)*SR/sr)); X=np.fft.rfft(x); Y=np.zeros(n//2+1,complex); k=min(len(X),len(Y)); Y[:k]=X[:k]; return np.fft.irfft(Y,n)*n/len(x)
def clip(x,fade=0.1):
    o=max(A.onset(x)-int(0.002*SR),0); y=np.zeros(N); s=x[o:o+N].copy()
    fo=int(fade*SR); s[-fo:]*=np.linspace(1,0,fo); y[:len(s)]=s; return y
def bp(x,lo,hi):
    X=np.fft.rfft(x); f=np.fft.rfftfreq(len(x),1/SR); X[(f<lo)|(f>=hi)]=0; return np.fft.irfft(X,len(x))
def env(x,ms):
    n=int(SR*ms/1000); return np.sqrt(np.convolve(x*x,np.ones(n)/n,mode="same"))
sr,d=A.load(A.REF+"16-Snare.wav"); rec=clip(resample(d[:,9],sr))
on=clip(resample(f64(R+"target/out/cheap_air/C4_longon_5_0.3.f64"),96000),0.03)
off=clip(resample(f64(R+"target/out/cheap_air/C4_off_5_0.3.f64"),96000),0.03)
tt=np.array([0,3,24,118,200,285,600.0]); LL=np.array([40,0,10,20,30,40,77.0])
shape=10**(-np.interp(t*1000,tt,LL)/20)
# ③ 물리 고역의 길이만 늘림
lo_,hi_=bp(on,0,1500),bp(on,1500,24000)
e=env(hi_,10); k=int(np.argmax(e[:int(0.06*SR)])); tgt=e[k]*10**(-np.interp((t-t[k])*1000,tt[1:]-3,LL[1:])/20); tgt[:k]=0
g=np.clip(tgt/np.maximum(e,1e-30),1,10**(45/20)); g=np.convolve(g,np.ones(240)/240,mode="same"); g=np.maximum(g,1)
c3=lo_+g*hi_
# ④ OFF 몸통(감쇠 추가 없음) + 합성 잡음
rng=np.random.default_rng(20261130); W=np.fft.rfft(rng.standard_normal(N)); f=np.fft.rfftfreq(N,1/SR)
n100=int(0.1*SR); Eb=np.sum(off[:n100]**2); noise=np.zeros(N)
for lo,hi,L in [(1000,2000,-19.3),(2000,4000,-22.0),(4000,8000,-23.6),(8000,16000,-35.0)]:
    Y=W.copy(); Y[(f<lo)|(f>=hi)]=0; y=np.fft.irfft(Y,N)*shape; noise+=np.sqrt(Eb*10**(L/10)/np.sum(y[:n100]**2))*y
c4=off+noise
norm=lambda x:x/np.sqrt(np.mean(x[:int(0.3*SR)]**2))
clips=[norm(rec),norm(on),norm(c3),norm(c4)]
for nm,c in zip(["① 녹음","② C4 ON","③ ON+고역 늘림","④ OFF+합성잡음"],clips):
    print(nm, np.round(D.measure(c,SR),1), "최대 이득 dB" if nm.startswith("③") else "", f"{20*np.log10(g.max()):.0f}" if nm.startswith("③") else "")
gap=np.zeros(int(0.5*SR)); seq=[]
for c in clips: seq+=[c,gap]
out=np.concatenate(seq+seq); out=out/np.abs(out).max()*0.7
def wav(p,x):
    b=(np.clip(x,-1,1)*32767).astype("<i2").tobytes()
    open(p,"wb").write(b"RIFF"+struct.pack("<I",36+len(b))+b"WAVEfmt "+struct.pack("<IHHIIHH",16,1,1,SR,SR*2,2,16)+b"data"+struct.pack("<I",len(b))+b)
wav(R+"target/out/hybrid/snare_split_test.wav",out); print("written",len(out)/SR,"s")
