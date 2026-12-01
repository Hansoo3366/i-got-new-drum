use ignd_core::air::AirVolume; use ignd_core::snare::*; use std::io::Write; use std::sync::atomic::{AtomicUsize,Ordering};
fn main(){ let air=AirVolume{inside:false,outside:true,margin_m:0.12,absorbing:true,layers:Some(8),graded:false,wall_mass:true};
 let mut jobs=vec![]; for (n,m,on) in [("base",false,true),("L",true,true),("offL",true,false)] { for v in [1.0,5.0,10.0]{ for r in [0.0,0.15,0.3,0.45,0.6]{
  jobs.push((format!("{n}_{v}_{r}"),Params{fs:96_000.0,seconds:0.16,speed_m_s:v,strike_rho:r,strainer_on:on,head_loss:m.then_some((20.0,5.0e-4)),wire_ends_on_head:m&&on,wire_tension_spread:if m{0.2}else{0.0},air_volume:Some(air),..Params::default()})); }}}
 let next=AtomicUsize::new(0); std::thread::scope(|s|{ for _ in 0..8 { s.spawn(||{ while let Some((n,p))=jobs.get(next.fetch_add(1,Ordering::Relaxed)){ let o=simulate(p).unwrap();
  for (t,x) in [("b",&o.batter_pressure),("r",&o.resonant_pressure)] { let mut b=vec![]; for v in x.iter(){b.extend_from_slice(&v.to_le_bytes());} std::fs::File::create(format!("target/out/split5/{n}_{t}.f64")).unwrap().write_all(&b).unwrap(); } } }); } }); println!("{}",jobs.len()); }
