import subprocess,shutil,os
R='.';W='target/adhoc/mutw5'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
def run(f,n,a,b):
    F=W+'/crates/ignd-core/src/'+f;s=open(F).read()
    if s.count(a)!=1: print(n,'NOT APPLIED',s.count(a));return
    open(F,'w').write(s.replace(a,b))
    r=subprocess.run('cargo test --release -p ignd-core --test snare',shell=True,cwd=W,capture_output=True,text=True);o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True);open(F,'w').write(s)
run('snare.rs','sag sign','preload_m - sag_m','preload_m + sag_m')
run('snare.rs','sag no 4','sag_m * 4.0 * xi','sag_m * xi')
run('snare.rs','sag flat','sag_m * 4.0 * xi * (1.0 - xi)','sag_m')
run('snare.rs','sag zero','sag_m * 4.0 * xi * (1.0 - xi)','0.0')
run('snare.rs','xi shift','c as f64 / (nodes + 1) as f64','c as f64 / nodes as f64')
run('snare.rs','step e','let e = resonant.up[node] - wp[i] + gap[i];\n                let s = resonant.un[node] - wx[i] + gap[i] - e;\n                let g','let e = resonant.up[node] - wp[i];\n                let s = resonant.un[node] - wx[i] + gap[i] - e;\n                let g')
run('snare.rs','step s','let s = resonant.un[node] - wx[i] + gap[i] - e;\n                let g','let s = resonant.un[node] - wx[i] - e;\n                let g')
run('snare.rs','energy un','(law_w.potential(resonant.un[node] - wx[i] + gap[i])','(law_w.potential(resonant.un[node] - wx[i])')
run('snare.rs','guard extra','has_extra && gap.iter()','has_extra && preload.iter()')
run('performance.rs','perform guard','        || p.wire_sag_m != 0.0\n','')
run('snare.rs','call args','gap_at(c, wn, preload[t], p.wire_sag_m)','gap_at(c, wn, 0.0, p.wire_sag_m)')
