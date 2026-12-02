import subprocess,shutil,os
R='.';W='target/adhoc/mutw13'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
def run(f,n,a,b):
    F=W+'/crates/'+f;s=open(F).read()
    if s.count(a)!=1: print(n,'NOT APPLIED',s.count(a));return
    open(F,'w').write(s.replace(a,b))
    r=subprocess.run('cargo test --release --workspace -- research preset performance single_strike energy_balance rejects',shell=True,cwd=W,capture_output=True,text=True);o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True);open(F,'w').write(s)
P='ignd-core/src/performance.rs';D='ignd-core/src/snare_render.rs';C='ignd-core/src/snare_spec.rs'
run(P,'no push','            a.push((&mut batter.un, bg), (&mut resonant.un, rg));\n','')
run(P,'no advance','            a.advance((&batter.u, &batter.un), (&resonant.u, &resonant.un));\n','')
run(P,'no air energy','                e += a.energy();\n','')
run(P,'b1 batter','batter.kinetic_and_potential(c2b, b1b, k)','batter.kinetic_and_potential(c2b, b1r, k)')
run(P,'extra mass c2','(p.batter.area_density_kg_m2 + extra_mass)','p.batter.area_density_kg_m2')
run(P,'uniform','let uniform = p.air && !p.air_volume.is_some_and(|a| a.inside);','let uniform = p.air;')
run(P,'mic record','                o.push(a.pressure_at(m));\n','')
run(P,'preload guard','if p.air_volume.is_some() && (p.wire_preload_m != 0.0 || p.wire_gap_spread_m != 0.0) {','if false {')
run(P,'spread guard','(p.wire_preload_m != 0.0 || p.wire_gap_spread_m != 0.0)','(p.wire_preload_m != 0.0)')
run(P,'gel guard','        || p.gel.is_some()\n    {','    {')
run(D,'guard on preset','    for s in &score.switches {','    for s in score.switches.iter().filter(|_| spec.render.preset.is_none()) {')
run(D,'preset lever','        lever_work_j: o.lever_work_j,\n        switch_guard: Vec::new(),\n    };\n    Ok((mix, stats))','        lever_work_j: 0.0,\n        switch_guard: Vec::new(),\n    };\n    Ok((mix, stats))')
run(C,'preload preset','        if self.instrument.strainer.preload_m != 0.0 {\n            return Err("연구용 프리셋은 예압 0','        if false {\n            return Err("연구용 프리셋은 예압 0')
