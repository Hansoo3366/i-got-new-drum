import subprocess,shutil,os
R='.';W='target/adhoc/mutw'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
P=W+'/crates/ignd-core/src/snare.rs';src=open(P).read()
M=[('bend sign','- self.bend * l4','+ self.bend * l4'),('bend half','- self.bend * l4','- 0.5 * self.bend * l4'),
('hf forward','self.hf * (l - lap(wp, i))','self.hf * l'),('hf half','self.hf * (l - lap(wp, i))','0.5 * self.hf * (l - lap(wp, i))'),
('hf sign','+ self.hf * (l','- self.hf * (l'),('stable off','self.lam + 4.0 * self.bend + 2.0 * self.hf <= 1.0','true'),
('energy bend','bend * (dn - lap_now) * (dx - lap_next)','0.0 * bend * (dn - lap_now) * (dx - lap_next)'),
('chi sign','cons + c * (s','cons - c * (s'),('extra ignored','if has_extra {\n                let row = r','if false {\n                let row = r'),
('hf in undamped','let sigma1 = if p.damping { extra.hf_damping_m2_s } else { 0.0 };','let sigma1 = extra.hf_damping_m2_s;'),
('chi in undamped','p.damping { extra.contact_loss_s_m }','true { extra.contact_loss_s_m }'),
('clamped end','if i == 0 || i == m {\n                0.0','if i == 0 {\n                2.0 * z[1]\n            } else if i == m {\n                2.0 * z[m - 1]'),
('preload guard','has_extra && preload.iter()','false && preload.iter()')]
import re
for n,a,b in M:
    s=src
    if s.count(a)!=1:
        # rustfmt가 줄을 나눴을 수 있다
        q=re.escape(a).replace(r'\ ',r'\s+').replace(r'\{',r'\{')
        m=re.findall(q,s)
        if len(m)!=1: print(n,'NOT APPLIED',len(m));continue
        s=s.replace(m[0],b)
    else: s=s.replace(a,b)
    open(P,'w').write(s)
    r=subprocess.run('cargo test --release -p ignd-core wire',shell=True,cwd=W,capture_output=True,text=True)
    o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True)
open(P,'w').write(src)
