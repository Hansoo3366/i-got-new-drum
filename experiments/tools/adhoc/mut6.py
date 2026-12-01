import subprocess,shutil,os
R='.';W='target/adhoc/mutw6'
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
r3('no tension force','(stiff * (ww[inner] - ww[end])','(0.0 * (ww[inner] - ww[end])')
r3('force sign','(stiff * (ww[inner] - ww[end])','(stiff * (ww[end] - ww[inner])')
r3('mass x2','let m = 0.5 * wcell / (k * k);','let m = wcell / (k * k);')
r3('no implicit mass','free / (1.0 + g * m * (1.0 + wb))','free')
r3('end not following','                wx[end] = resonant.un[node];\n','')
r3('energy mass','e += 0.25 * wcell * v * v;','e += 0.0 * v;')
r3('energy tension','e += 0.5 * stiff * ww[end] * (wx[end] - wx[inner]);','')
r3('stiff scale','let stiff = wlam[t] * wcell / (k * k);\n            for (node','let stiff = 0.5 * wlam[t] * wcell / (k * k);\n            for (node')
r3('right end','row + half + reach));','row + half + reach - 1));')
r3('guard preload','if has_preload || has_extra || p.record_wires {\n            return Err("와이어 끝','if has_extra || p.record_wires {\n            return Err("와이어 끝')
r3('guard extra','if has_preload || has_extra || p.record_wires {\n            return Err("와이어 끝','if has_preload || p.record_wires {\n            return Err("와이어 끝')
r3('guard record','if has_preload || has_extra || p.record_wires {\n            return Err("와이어 끝','if has_preload || has_extra {\n            return Err("와이어 끝')
run('performance.rs','perform guard','        || p.wire_ends_on_head\n','')
