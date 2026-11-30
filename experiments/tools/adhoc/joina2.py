exec(open('target/adhoc/rev/joinb4.py').read().split("out=[]")[0])
import numpy as np
ab=lambda p:rs(np.frombuffer(open(p,'rb').read(),'<f8'),96000)
out=[]
for z in (rec,ab('target/out/cheap_air/listen_A0.f64'),ab('target/out/air/listen_A2_on.f64')):
    i=A.onset(z);z=z[max(0,i-240):][:24000].copy();z=np.pad(z,(0,24000-len(z)));z[:240]*=np.linspace(0,1,240);z[-4800:]*=np.linspace(1,0,4800)
    z/=np.sqrt((z[:14400]**2).mean());out+=[z,np.zeros(int(.5*SR))]
z=np.concatenate(out);z*=.85/abs(z).max();d=(z*32767).astype('<i2').tobytes()
open('target/out/snare_cmp_a2.wav','wb').write(b'RIFF'+struct.pack('<I',36+len(d))+b'WAVEfmt '+struct.pack('<IHHIIHH',16,1,1,SR,2*SR,2,16)+b'data'+struct.pack('<I',len(d))+d);print(len(z)/SR,'s')
# 2 kHz 위 늦은 봉우리 확인
for n,z in(('A2',ab('target/out/air/listen_A2_on.f64')),):
    i=A.onset(z);s=z[i+int(.2*SR):i+int(.4*SR)];P=abs(np.fft.rfft(s*np.hanning(len(s)),1<<17))**2;f=np.fft.rfftfreq(1<<17,1/SR);print(n,'2 kHz 위 점유 %.1f%%'%(100*P[f>2000].sum()/P[f>60].sum()))
