exec(open('target/adhoc/rev/joinb4.py').read().split("out=[]")[0])
import numpy as np
ab=lambda p:rs(np.frombuffer(open(p,'rb').read(),'<f8'),96000)
out=[];D='target/out/cheap_air/'
for lab,z in (('rec',rec),('A0',ab(D+'A0_longon_5_0.3.f64')),('A2',ab('target/out/air/listen_A2_on.f64')),('C4',ab(D+'C4_longon_5_0.3.f64'))):
    i=A.onset(z);z=z[max(0,i-240):][:19200].copy();z=np.pad(z,(0,19200-len(z)));z[:240]*=np.linspace(0,1,240);z[-2400:]*=np.linspace(1,0,2400)
    z/=np.sqrt((z[:14400]**2).mean());out+=[z,np.zeros(int(.4*SR))]
z=np.concatenate(out);z*=.85/abs(z).max();d=(z*32767).astype('<i2').tobytes()
open('target/out/snare_cmp_c4.wav','wb').write(b'RIFF'+struct.pack('<I',36+len(d))+b'WAVEfmt '+struct.pack('<IHHIIHH',16,1,1,SR,2*SR,2,16)+b'data'+struct.pack('<I',len(d))+d);print(len(z)/SR,'s')
