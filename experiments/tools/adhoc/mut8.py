import subprocess,shutil,os
R='.';W='target/adhoc/mutw8'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
def run(f,n,a,b):
    F=W+'/crates/ignd-core/src/'+f;s=open(F).read()
    if s.count(a)!=1: print(n,'NOT APPLIED',s.count(a));return
    open(F,'w').write(s.replace(a,b))
    r=subprocess.run('cargo test --release -p ignd-core -- visc',shell=True,cwd=W,capture_output=True,text=True);o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True);open(F,'w').write(s)
run('air.rs','beta half','self.beta = ck * sigma;','self.beta = 0.5 * ck * sigma;')
run('air.rs','beta sign','let a = self.beta / (self.h * self.h);','let a = -self.beta / (self.h * self.h);')
run('air.rs','no loss','                *p += l;\n','') if False else run('air.rs','no loss','            *p += l;\n','            *p += 0.0 * l;\n')
run('air.rs','one sided','                    self.loss[c - step] += q;\n','')
run('air.rs','walls open','self.open[*c] &= !bit;','self.open[*c] &= 255 - 0 * bit;')
run('air.rs','outer x','u8::from(i > 0) |','1 |')
run('air.rs','outer z','u8::from(c >= plane) << 2','u8::from(false) << 2')
run('air.rs','limit','3.0 * ck * ck + 6.0 * ck * sigma <=','3.0 * ck * ck + 5.0 * ck * sigma <=')
run('air.rs','sign guard','!(sigma > 0.0 &&','!(sigma != 0.0 &&')
run('air.rs','graded guard','|| self.cfg.graded\n','|| false\n')
run('air.rs','energy term','0.25 / (AIR_DENSITY * SOUND_SPEED * SOUND_SPEED) * viscous','0.0 * viscous')
run('snare.rs','not set','            a.set_viscosity(p.air_viscosity_m)?;\n','')
run('snare.rs','no air guard','volume_air.is_none() && p.air_viscosity_m != 0.0','false')
run('performance.rs','perform guard','        || p.air_viscosity_m != 0.0\n','')
