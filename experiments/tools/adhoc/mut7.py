import subprocess,shutil,os
R='.';W='target/adhoc/mutw7'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
def run(f,n,a,b):
    F=W+'/crates/ignd-core/src/'+f;s=open(F).read()
    if s.count(a)!=1: print(n,'NOT APPLIED',s.count(a));return
    open(F,'w').write(s.replace(a,b))
    r=subprocess.run('cargo test --release -p ignd-core --test snare',shell=True,cwd=W,capture_output=True,text=True);o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True);open(F,'w').write(s)
import re as _r
def r3(n,a,b): run('snare.rs',n,a,b)
def r3(n,a,b): run('snare.rs',n,a,b)
r3('b0 half','        0.5 * s0,','        s0,')
r3('resonant not set','            resonant.set_loss(lr.0, lr.1, k);\n','')
r3('batter not set','            batter.set_loss(lb.0, lb.1, k);\n','')
r3('b1 factor','s1 * head.area_density_kg_m2 / (2.0 * head.tension_n_per_m)','s1 * head.area_density_kg_m2 / (head.tension_n_per_m)')
r3('energy b1 batter','kinetic_and_potential(c2b, b1b, k)','kinetic_and_potential(c2b, DAMPING_B1, k)')
r3('guard negative','!(s0 >= 0.0 && s1 >= 0.0)','false')
r3('guard big','lb.1 > DAMPING_B1','false')
r3('gain','        self.gain = self.a * k * k / self.cell;\n    }','    }')
r3('a','        self.a = 1.0 / (1.0 + b0 * k);\n        self.b0k','        self.b0k')
r3('dam','self.dam = 2.0 * b1 * c2 * k','self.dam = b1 * c2 * k')
run('performance.rs','perform guard','        || p.head_loss.is_some()\n','')
