use ignd_core::{air::AirVolume, snare::{simulate, Params}};
use std::time::Instant;
fn run(p:Params)->f64{let t=Instant::now();std::thread::scope(|s|{for i in 0..9{s.spawn(move||{let _=simulate(&Params{strike_rho:[0.0,0.15,0.3,0.0,0.15,0.3,0.0,0.15,0.3][i],speed_m_s:[1.0,1.0,1.0,5.0,5.0,5.0,10.0,10.0,10.0][i],..p}).unwrap();});}});t.elapsed().as_secs_f64()}
fn main(){
 let base=Params{seconds:0.5,..Params::default()};
 for i in 0..5 { let mut t=format!("{i}: base {:.2}",run(base)); for nd in [4usize,6,8]{ t+=&format!(" nd{nd} {:.2}",run(Params{air_volume:Some(AirVolume{inside:false,outside:true,margin_m:0.12,absorbing:true,layers:Some(nd),graded:false,wall_mass:true}),..base})); } println!("{t}"); }
}
