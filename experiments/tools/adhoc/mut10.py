import subprocess,shutil,os
R='.';W='target/adhoc/mutw10'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
def run(f,n,a,b):
    F=W+'/crates/ignd-core/src/'+f;s=open(F).read()
    if s.count(a)!=1: print(n,'NOT APPLIED',s.count(a));return
    open(F,'w').write(s.replace(a,b))
    r=subprocess.run('cargo test --release -p ignd-core --test snare -- attached strength sag tension',shell=True,cwd=W,capture_output=True,text=True);o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True);open(F,'w').write(s)
run('snare.rs','pressed guard','if pressed || p.wire_sag_m < 0.0 || has_extra','if p.wire_sag_m < 0.0 || has_extra')
run('snare.rs','negative sag','if pressed || p.wire_sag_m < 0.0 || has_extra','if pressed || has_extra')
run('snare.rs','pressed spread','let pressed = preload.iter().any(|d| *d != 0.0);','let pressed = preload.iter().any(|d| *d > 1.0);')
run('snare.rs','all rejected','if pressed || p.wire_sag_m < 0.0 || has_extra','if has_preload || p.wire_sag_m < 0.0 || has_extra')
run('snare.rs','sag sign','preload_m - sag_m * 4.0','preload_m + sag_m * 4.0')
