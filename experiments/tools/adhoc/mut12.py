import subprocess,shutil,os
R='.';W='target/adhoc/mutw12'
shutil.rmtree(W,ignore_errors=True);os.makedirs(W)
for d in('crates','examples','tests','Cargo.toml','Cargo.lock','clippy.toml'):
    (shutil.copytree if os.path.isdir(f'{R}/{d}') else shutil.copy)(f'{R}/{d}',f'{W}/{d}')
def run(f,n,a,b):
    F=W+'/crates/'+f;s=open(F).read()
    if s.count(a)!=1: print(n,'NOT APPLIED',s.count(a));return
    open(F,'w').write(s.replace(a,b))
    r=subprocess.run('cargo test --release --workspace -- preset',shell=True,cwd=W,capture_output=True,text=True);o=r.stdout+r.stderr
    print(n,'COMPILE' if 'could not compile' in o else 'CAUGHT' if r.returncode else 'MISSED',flush=True);open(F,'w').write(s)
C='ignd-core/src/snare_spec.rs';D='ignd-core/src/snare_render.rs';M='ignd-cli/src/main.rs'
run(D,'mix sign','.map(|(a, b)| a - b));','.map(|(a, b)| a + b));')
run(D,'no delay','vec![0.0; (time_s * p.fs).round() as usize]','vec![0.0; 0]')
run(D,'no resize','    mix.resize((spec.render.duration_s * p.fs).round() as usize, 0.0);\n','')
run(D,'no dispatch','    if spec.render.preset.is_some() {\n        return render_preset(spec);\n    }\n','')
run(D,'peak','    stats.peak_pressure_pa = pressure_pa.iter().fold(0.0f64, |m, v| m.max(v.abs()));\n','')
run(C,'loss','head_loss: Some((20.0, 5.0e-4)),','head_loss: None,')
run(C,'mic height','[0.7 * radius_m, 0.0, 0.05],','[0.7 * radius_m, 0.0, 0.07],')
run(C,'speed','speed_m_s: *speed_m_s,\n            strike_rho','speed_m_s: 5.0 + 0.0 * *speed_m_s,\n            strike_rho')
run(C,'inside','                inside: true,','                inside: false,')
run(C,'layers','layers: Some(8)','layers: Some(6)')
run(C,'viscosity','air_viscosity_m: 2.0e-6,','air_viscosity_m: 0.0,')
run(C,'one strike','            [Event::Strike {\n                position_normalized,\n                ..\n            }] =>','            [Event::Strike {\n                position_normalized,\n                ..\n            }, ..] =>')
run(C,'axis','if strike[0] != 0.0 || strike[1] < 0.0 {','if strike[1] < 0.0 {')
run(C,'negative','if strike[0] != 0.0 || strike[1] < 0.0 {','if strike[0] != 0.0 {')
run(C,'draft','if self.render.quality != Quality::Production {','if false {')
run(C,'preload','if self.instrument.strainer.preload_m != 0.0 || !self','if !self')
run(C,'engaged','preload_m != 0.0 || !self.instrument.strainer.engaged','preload_m != 0.0')
run(C,'serialize','#[serde(default, skip_serializing_if = "Option::is_none")]\n    pub preset','#[serde(default)]\n    pub preset')
run(C,'status','"게이트 미통과, 연구용";','"연구용";')
run(M,'full scale','        Preset::FULL_SCALE_PA,\n        out,','        FULL_SCALE_PA,\n        out,')
run(M,'signal','"signal": Preset::SIGNAL,','"signal": "dry",')
run(M,'notice','    eprintln!(\n        "프리셋','    if false { eprintln!("") }\n    println!(\n        "프리셋')
