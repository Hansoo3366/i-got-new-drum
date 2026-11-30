import numpy as np,struct
D='target/out/air/listen_'
seg=[]
for n in('A0_off','A3_off','A0_on','A2_on','A3_on'):
    x=np.frombuffer(open(D+n+'.f64','rb').read(),'<f8');N=len(x)
    X=np.fft.rfft(np.concatenate([x,np.zeros(N)]));X=X[:N//2+1].copy();X[-1]=0   # 96k→48k 대역 제한(2배 영채움)
    y=np.fft.irfft(X,N)[:N//2]*0.5
    y=y[int(.0025*48000):].copy();y[-480:]*=np.linspace(1,0,480);seg+=[y,np.zeros(int(.35*48000))];print(n,'peak',round(float(abs(y).max()),1),'Pa')
z=np.concatenate(seg);z/=abs(z).max()/.8
d=(z*32767).astype('<i2').tobytes()
open('target/out/snare_cmp_air.wav','wb').write(b'RIFF'+struct.pack('<I',36+len(d))+b'WAVEfmt '+struct.pack('<IHHIIHH',16,1,1,48000,96000,2,16)+b'data'+struct.pack('<I',len(d))+d);print(len(z)/48000,'s')
