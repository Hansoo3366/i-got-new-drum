import subprocess,shutil,os
R='.';W='target/adhoc/mutw11'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
def run(f,n,a,b):
    F=W+'/crates/ignd-core/src/'+f;s=open(F).read()
    if s.count(a)!=1: print(n,'NOT APPLIED',s.count(a));return
    open(F,'w').write(s.replace(a,b))
    r=subprocess.run('cargo test --release -p ignd-core -- gel',shell=True,cwd=W,capture_output=True,text=True);o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True);open(F,'w').write(s)
run('snare.rs','force sign','batter.un[*q] += gain * f;','batter.un[*q] -= gain * f;')
run('snare.rs','pad sign','w2[i] = wf - kk / m * f;','w2[i] = wf + kk / m * f;')
run('snare.rs','no denominator','/ (1.0 + half * (kk / m + gain))','')
run('snare.rs','stiffness half','kappa = m * w0 * w0','kappa = 0.5 * m * w0 * w0')
run('snare.rs','damper factor','2.0 * gel.damping_ratio * m * w0','gel.damping_ratio * m * w0')
run('snare.rs','damper in undamped','let c = if damping {','let c = if true {')
run('snare.rs','energy potential','+ 0.5 * self.kappa * d0 * d1','')
run('snare.rs','energy kinetic','e += 0.5 * self.m * v * v','e += 0.0 * self.m * v * v')
run('snare.rs','no swap','            g.swap();\n        }\n        batter.advance','        }\n        batter.advance')
run('snare.rs','no step','            g.step(&mut batter, k);\n','')
run('snare.rs','share check','layer / light + gel_share >','layer / light >')
run('snare.rs','overlap','patch.nodes.iter().any(|q| disc.iter().any(|(d, _)| d == q))','false')
run('snare.rs','air needed','if p.air_volume.is_none() || p.tension_modulation != 0.0 {','if p.tension_modulation != 0.0 {')
run('snare.rs','modulation','if p.air_volume.is_none() || p.tension_modulation != 0.0 {','if p.air_volume.is_none() {')
run('snare.rs','mass check','gel.mass_kg > 0.0 && ','')
run('snare.rs','hz check','gel.resonance_hz > 0.0 && ','')
run('snare.rs','area','let radius = sqrt(gel.area_m2 / PI);','let radius = sqrt(gel.area_m2);')
run('performance.rs','perform guard','        || p.gel.is_some()\n','')
