use ignd_core::{air::AirVolume, snare::{simulate, Params}};
use std::time::Instant;
fn run(p:Params)->f64{let t=Instant::now();std::thread::scope(|s|{for i in 0..9{s.spawn(move||{let _=simulate(&Params{strike_rho:[0.0,0.15,0.3,0.0,0.15,0.3,0.0,0.15,0.3][i],speed_m_s:[1.0,1.0,1.0,5.0,5.0,5.0,10.0,10.0,10.0][i],..p}).unwrap();});}});t.elapsed().as_secs_f64()}
fn main(){
 let base=Params{seconds:0.5,..Params::default()};
 for (n,nd) in [("base",0usize),("nd4",4),("nd5",5),("nd6",6),("nd8",8)]{
  let p=if nd==0{base}else{Params{air_volume:Some(AirVolume{inside:false,outside:true,margin_m:0.12,absorbing:true,layers:Some(nd),graded:true}),..base}};
  let v:Vec<String>=(0..5).map(|_|format!("{:.2}",run(p))).collect(); println!("{n}: {}",v.join(" "));
 }
 let t=Instant::now(); simulate(&Params{air_volume:Some(AirVolume{inside:false,outside:true,margin_m:0.12,absorbing:true,layers:Some(4),graded:true}),..base}).unwrap(); println!("nd4 single {:.2} s",t.elapsed().as_secs_f64());
}
