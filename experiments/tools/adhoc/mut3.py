import subprocess,shutil,os
R='.';W='target/adhoc/mutw3'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
F=W+'/crates/ignd-core/src/air.rs'

M_ALL=[('thin layer pressure','self.dz[a / plane] / area','self.h / area'),('thin layer kz','self.k / self.dz[z];\n','self.k / self.h;\n'),
('gap velocity','(0.5 * (self.dz[z - 1] + self.dz[z])))\n            } else','(self.dz[z]))\n            } else'),
('edge scale','h / dz[z]','1.0'),('run area','difference_sum(&un[r.clone()], &u[r]) / k * self.node_area','difference_sum(&un[r.clone()], &u[r]) / k * 0.9 * self.node_area'),
('run force','let d = gain * self.node_area * sum;','let d = 0.9 * gain * self.node_area * sum;'),('energy dz','sum * area * self.dz[z]','sum * area * self.h'),
('thin guard','if rate > 1.0 {','if rate > 100.0 {'),('wrong face','let mut face = face_of[j * nx + i];','let mut face = 0 * (j * nx + i);'),
('inverse','drive * e.inverse','drive')]
for n,a,b in M_ALL:
    s=open(F).read()
    if s.count(a)!=1: print(n,'NOT APPLIED',s.count(a),flush=True);continue
    open(F,'w').write(s.replace(a,b))
    r=subprocess.run('cargo test --release -p ignd-core -- air coarse',shell=True,cwd=W,capture_output=True,text=True);o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True);open(F,'w').write(s)
