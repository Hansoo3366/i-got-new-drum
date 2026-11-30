import struct,numpy as np,sys
S='target/adhoc/rev/'
def rd(n):
    b=open(S+n+'.wav','rb').read();i=12
    while i+8<=len(b):
        k,l=b[i:i+4],struct.unpack('<I',b[i+4:i+8])[0]
        if k==b'data': raw=b[i+8:i+8+l]
        if k==b'fmt ': print(n,struct.unpack('<HHIIHH',b[i+8:i+24]))
        i+=8+l+(l&1)
    a=np.frombuffer(raw,np.uint8).reshape(-1,3).astype(np.int32);v=a[:,0]|(a[:,1]<<8)|(a[:,2]<<16);return np.where(v>=1<<23,v-(1<<24),v)/8388608.
x,y=rd('base'),rd('t10')
print([round(float(abs(v).max()),4) for v in(x,y)])
z=np.concatenate([x,np.zeros(24000),y]);z=z/abs(z).max()*.8
d=(z*32767).astype('<i2').tobytes()
open('target/out/snare_cmp_revival.wav','wb').write(b'RIFF'+struct.pack('<I',36+len(d))+b'WAVEfmt '+struct.pack('<IHHIIHH',16,1,1,48000,96000,2,16)+b'data'+struct.pack('<I',len(d))+d)
print(len(z)/48000,'s')
