import subprocess,shutil,os
R='.';W='target/adhoc/mutw4'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
def run(f,n,a,b):
    F=W+'/crates/ignd-core/src/'+f;s=open(F).read()
    if s.count(a)!=1: print(n,'NOT APPLIED',s.count(a));return
    open(F,'w').write(s.replace(a,b))
    r=subprocess.run('cargo test --release -p ignd-core -- coarse wall volume',shell=True,cwd=W,capture_output=True,text=True);o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True);open(F,'w').write(s)
run('snare.rs','gain not scaled','        self.gain /= ratio;\n','')
run('snare.rs','lam not scaled','        self.lam /= ratio;\n','')
run('snare.rs','cell not scaled','        self.cell *= ratio;\n','')
run('snare.rs','c2 resonant','(p.resonant.area_density_kg_m2 + extra_mass)','p.resonant.area_density_kg_m2')
run('snare.rs','no mass','            batter.add_mass(extra_mass);\n','')
run('air.rs','mass half','Ok(0.5 * AIR_DENSITY * outer_layers','Ok(0.25 * AIR_DENSITY * outer_layers')
run('snare.rs','tension guard','extra_mass != 0.0 && p.tension_modulation != 0.0','false && p.tension_modulation != 0.0')
