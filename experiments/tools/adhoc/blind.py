import sys,glob,json,secrets,random,struct,os,numpy as np
sys.path.insert(0,'experiments/tools');sys.dont_write_bytecode=True
import attack_metrics as A
SR=48000;OUT='target/out/blind/';KEY='target/out/blind_key/';T='target/adhoc/rev/tts/'
def resample(x,sr):
    # FFT 리샘플(앞뒤 영채움으로 순환 겹침을 막음)
    x=np.asarray(x,float);pad=int(.1*sr);x=np.concatenate([np.zeros(pad),x,np.zeros(pad)])
    n=len(x)-len(x)%(sr//np.gcd(sr,SR));x=x[:n];m=n*SR//sr
    X=np.fft.rfft(x);Y=np.zeros(m//2+1,complex);c=min(len(X),len(Y));Y[:c]=X[:c]
    return np.fft.irfft(Y,m)*m/n
files=sorted(glob.glob(A.REF+'*-Snare.wav'));src=[]
def real(i,c):
    sr,x=A.load(files[i]);return resample(x[:,c],sr),f"real {os.path.basename(files[i])} ch{c}"
src+=[real(14,9),real(20,5),real(8,8)]
for n in('A0_off','A0_on','A3_off','A3_on'):
    src.append((resample(np.frombuffer(open(f'target/out/air/listen_{n}.f64','rb').read(),'<f8'),96000),f"model {n}"))
rng=np.random.default_rng(secrets.randbits(64))
t=np.arange(int(.5*SR))/SR
src.append((rng.standard_normal(len(t)),"control steady white noise"))
src.append((np.sin(2*np.pi*440*t)*np.exp(-t/.15),"control decaying 440 Hz sine"))
src.append((src[1][0].copy(),"duplicate of "+src[1][1]))
clips=[]
for x,name in src:
    i=A.onset(x);a=max(0,i-int(.005*SR));x=x[a:a+int(.5*SR)];x=np.pad(x,(0,int(.5*SR)-len(x)))
    x=x.copy();x[:240]*=np.linspace(0,1,240);x[-4800:]*=np.linspace(1,0,4800)   # 앞 5 ms, 뒤 100 ms
    r=np.sqrt((x[:int(.3*SR)]**2).mean());clips.append((x/r,name))
# 모두 같은 RMS(0-300 ms). 가장 큰 피크가 0.9가 되도록 한 배율
g=.9/max(abs(x).max() for x,_ in clips)
order=list(range(10));random.SystemRandom().shuffle(order)
def wav(p,z):
    d=(np.clip(z,-1,1)*32767).astype('<i2').tobytes()
    open(p,'wb').write(b'RIFF'+struct.pack('<I',36+len(d))+b'WAVEfmt '+struct.pack('<IHHIIHH',16,1,1,SR,2*SR,2,16)+b'data'+struct.pack('<I',len(d))+d)
def tts(i):
    b=open(f'{T}{i}.wav','rb').read();j=12
    while j+8<=len(b):
        k,n=b[j:j+4],struct.unpack('<I',b[j+4:j+8])[0]
        if k==b'data': return np.frombuffer(b[j+8:j+8+n],'<i2')/32768*.5
        j+=8+n+(n&1)
floor=lambda n:rng.standard_normal(n)*10**(-70/20)   # 모든 조각에 같은 바닥 잡음(-70 dBFS): 디지털 무음이 단서가 되지 않게
gap=lambda s:np.zeros(int(s*SR));whole=[gap(.3)];key={}
for k,o in enumerate(order,1):
    x,name=clips[o];c=np.concatenate([gap(.15),x*g,gap(.35),x*g,gap(.25)]);c=c+floor(len(c))
    wav(f'{OUT}sound_{k:02}.wav',c);key[k]=name
    v=tts(k);whole+=[v,gap(.3),c,gap(.5)]
z=np.concatenate(whole);wav(OUT+'all_sounds.wav',z)
json.dump(key,open(KEY+'answer_key.json','w'),ensure_ascii=False,indent=1)
print("길이",round(len(z)/SR,1),"s, 피크",round(float(abs(z).max()),3),"항목",len(key),"RMS 같은지",len({round(float(np.sqrt((x[:14400]**2).mean())),6) for x,_ in clips})==1)
