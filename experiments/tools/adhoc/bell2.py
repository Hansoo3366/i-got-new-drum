import numpy as np,glob,os
S='target/adhoc/bell/'
sr=96000
for p in sorted(glob.glob(S+'*.f64')):
    x=np.frombuffer(open(p,'rb').read(),'<f8');i=int(np.argmax(abs(x)>.02*abs(x).max()));x=x[i:]
    s=x[int(.2*sr):int(.38*sr)];N=1<<17;P=abs(np.fft.rfft(s*np.hanning(len(s)),N))**2;f=np.fft.rfftfreq(N,1/sr)
    m=f>2000;k=np.where(m)[0][P[m].argmax()]
    tot=lambda a,b:(x[int(a*sr):int(b*sr)]**2).mean()
    print(f"{os.path.basename(p):18} 200-380 ms 수준 {10*np.log10(tot(.2,.38)/tot(0,.06)):6.1f} dB | 2 kHz 위 최대 {f[k]:7.0f} Hz, 그 봉우리 ±150 Hz의 점유 {100*P[abs(f-f[k])<150].sum()/P[f>60].sum():5.1f}%")
