import sys,glob,struct,numpy as np
sys.path.insert(0,'experiments/tools');sys.dont_write_bytecode=True
import attack_metrics as A
SR=48000
def rs(x,sr):
    x=np.asarray(x,float);n=len(x)-len(x)%(sr//np.gcd(sr,SR));x=x[:n];m=n*SR//sr;X=np.fft.rfft(x);Y=np.zeros(m//2+1,complex);c=min(len(X),len(Y));Y[:c]=X[:c];return np.fft.irfft(Y,m)*m/n
sr,x=A.load(A.REF+'16-Snare.wav');rec=rs(x[:,9],sr)
rd=lambda n:rs(np.frombuffer(open(f'target/out/cheap_air/listen_{n}.f64','rb').read(),'<f8'),96000)
out=[]
for lab,z in(('녹음 위 마이크 16-Snare',rec),('이전 기본 A0',rd('A0')),('성긴 바깥 공기 B4',rd('B4'))):
    i=A.onset(z);z=z[max(0,i-240):][:24000].copy();z=np.pad(z,(0,24000-len(z)));z[:240]*=np.linspace(0,1,240);z[-4800:]*=np.linspace(1,0,4800)
    z/=np.sqrt((z[:14400]**2).mean());out+=[z,np.zeros(int(.5*SR))]
z=np.concatenate(out);z*=.85/abs(z).max();d=(z*32767).astype('<i2').tobytes()
open('target/out/snare_cmp_cheap_air.wav','wb').write(b'RIFF'+struct.pack('<I',36+len(d))+b'WAVEfmt '+struct.pack('<IHHIIHH',16,1,1,SR,2*SR,2,16)+b'data'+struct.pack('<I',len(d))+d);print(len(z)/SR,'s')
