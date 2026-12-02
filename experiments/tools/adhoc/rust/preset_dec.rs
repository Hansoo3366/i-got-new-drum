use ignd_core::resample::decimate_by_two; use ignd_core::snare_render::preset_mix; use ignd_core::snare_spec::SnareSpec;
fn rd(p:&str)->Vec<f64>{ std::fs::read(p).unwrap().chunks(8).map(|c|f64::from_le_bytes(c.try_into().unwrap())).collect() }
fn wr(p:&str,v:&[f64]){ let b:Vec<u8>=v.iter().flat_map(|x|x.to_le_bytes()).collect(); std::fs::write(p,b).unwrap(); }
fn main(){ for c in ["1_0.3","10_0.3","5_0.6"]{
 let s=SnareSpec::from_json(&std::fs::read_to_string(format!("target/out/preset/{c}.json")).unwrap(),false).unwrap();
 let (mix,_)=preset_mix(&s).unwrap(); let (a,b)=(rd(&format!("target/out/ablate/Sc_{c}_m0.f64")),rd(&format!("target/out/ablate/Sc_{c}_m1.f64")));
 let same=mix.len()==a.len() && mix.iter().zip(a.iter().zip(&b)).all(|(m,(x,y))| m.to_bits()==(x-y).to_bits()); println!("{c} 프리셋 96 kHz = Sc 파일: {same}");
 let (a,b)=(rd(&format!("target/out/ablate/S_{c}_m0.f64")),rd(&format!("target/out/ablate/S_{c}_m1.f64"))); let m:Vec<f64>=a.iter().zip(&b).map(|(x,y)|x-y).collect(); wr(&format!("target/out/preset/S_{c}.f64"),&decimate_by_two(&m));
 wr(&format!("target/out/preset/C_{c}.f64"),&decimate_by_two(&rd(&format!("target/out/stage7/Q1_{c}_dry.f64")))); } }
