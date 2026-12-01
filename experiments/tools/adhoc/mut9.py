import subprocess,shutil,os
R='.';W='target/adhoc/mutw9'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
def run(f,n,a,b):
    F=W+'/crates/ignd-core/src/'+f;s=open(F).read()
    if s.count(a)!=1: print(n,'NOT APPLIED',s.count(a));return
    open(F,'w').write(s.replace(a,b))
    r=subprocess.run('cargo test --release -p ignd-core -- mic',shell=True,cwd=W,capture_output=True,text=True);o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True);open(F,'w').write(s)
run('air.rs','x offset','at[0] / self.h + self.nx as f64 / 2.0 - 0.5','at[0] / self.h + self.nx as f64 / 2.0')
run('air.rs','z sign','top as f64 - at[2] / self.h - 0.5','top as f64 + at[2] / self.h - 0.5')
run('air.rs','weights','if next == 1 { f } else { 1.0 - f }','if next == 1 { 1.0 - f } else { f }')
run('air.rs','above guard','let above = at[2] >= self.h;','let above = at[2] >= 0.0;')
run('air.rs','below guard','let below = -at[2] - depth >= self.h;','let below = -at[2] - depth >= 0.0;')
run('air.rs','side guard','|| !(above || below)','|| false')
run('air.rs','x range','inside(g[0], self.nx) && ','')
run('air.rs','y range','inside(g[1], self.ny) && ','')
run('air.rs','z range',' && inside(g[2], self.nz)','')
run('air.rs','outside guard','!self.cfg.outside\n            || self.cfg.graded','self.cfg.graded')
run('snare.rs','no air guard','None => return Err("마이크는 3차원 공기에서만 쓸 수 있습니다".into()),','None => Vec::new(),')
run('snare.rs','no record','                o.push(a.pressure_at(m));\n','')
run('snare.rs','depth','a.mic(*at, p.depth_m)','a.mic(*at, 0.0)')
