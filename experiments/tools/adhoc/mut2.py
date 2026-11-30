import subprocess,shutil,os,re
R='.';W='target/adhoc/mutw2'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
F=W+'/crates/ignd-core/src/'
M=[('air.rs','force sign','sum -= w * p[b]','sum += w * p[b]'),
('air.rs','inject above sign','self.p[*a] -= unit * q','self.p[*a] += unit * q'),
('air.rs','inject scale','unit * q;\n                }\n                if below','0.5 * unit * q;\n                }\n                if below'),
('air.rs','kappa','AIR_DENSITY * SOUND_SPEED * SOUND_SPEED * self.k / self.h;\n        for z','0.9 * AIR_DENSITY * SOUND_SPEED * SOUND_SPEED * self.k / self.h;\n        for z'),
('air.rs','cv','let cv = self.k / (AIR_DENSITY * self.h)','let cv = 0.9 * self.k / (AIR_DENSITY * self.h)'),
('air.rs','no shell','blocked_x[z].push(z * nx * ny + c);\n                    }','}'),
('air.rs','no head wall','blocked_z[z].push(z * nx * ny + c);','let _ = c;'),
('air.rs','edge inertance','e.state += self.k * e.inertance * mean','e.state += 0.0 * self.k * e.inertance * mean'),
('air.rs','edge rigid','self.p[e.cell] = 2.0 * mean - e.before','self.p[e.cell] = free'),
('air.rs','edge conductance','a += cosine / (AIR_DENSITY * SOUND_SPEED)','a += 4.0 * cosine / (AIR_DENSITY * SOUND_SPEED)'),
('air.rs','gather area','/ k * self.node_area','/ k * 0.9 * self.node_area'),
('snare.rs','double cavity','p.air && !p.air_volume.is_some_and(|a| a.inside)','p.air'),
('snare.rs','no advance','a.advance((&batter.u, &batter.un), (&resonant.u, &resonant.un))','let _ = a'),
('snare.rs','no push','a.push((&mut batter.un, bg), (&mut resonant.un, rg))','let _ = (a, bg, rg)'),
('performance.rs','perform accepts air','|| p.air_volume.is_some()','|| false')]
for f,n,a,b in M:
    src=open(F+f).read()
    if src.count(a)!=1: print(n,'NOT APPLIED',src.count(a),flush=True);continue
    open(F+f,'w').write(src.replace(a,b))
    r=subprocess.run('cargo test --release -p ignd-core',shell=True,cwd=W,capture_output=True,text=True)
    o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True)
    open(F+f,'w').write(src)
