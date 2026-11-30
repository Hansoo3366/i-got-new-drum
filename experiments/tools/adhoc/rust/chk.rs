use ignd_core::{air::AirVolume, snare::{simulate, Params}};
use std::time::Instant;
fn main(){
 // 이전 A2 파일과 비트 일치
 let a=simulate(&Params{fs:96_000.0,seconds:0.12,speed_m_s:5.0,strike_rho:0.3,strainer_on:true,air_volume:Some(AirVolume{inside:false,outside:true,margin_m:0.12,absorbing:true,layers:None,graded:false}),..Params::default()}).unwrap();
 let b=std::fs::read("target/out/air/A2_on_5_0.3_sum.f64").unwrap();
 let old:Vec<f64>=b.chunks(8).map(|c|f64::from_le_bytes(c.try_into().unwrap())).collect();
 println!("A2 bit identical: {}",a.pressure==old);
 for nd in [4usize,5,6,8]{ for fs in [48_000.0]{ let t=Instant::now(); let o=simulate(&Params{fs,seconds:0.5,strainer_on:true,air_volume:Some(AirVolume{inside:false,outside:true,margin_m:0.12,absorbing:true,layers:Some(nd),graded:true}),..Params::default()}); match o{Ok(o)=>println!("nd {nd} fs {fs}: {:.2} s diverged {}",t.elapsed().as_secs_f64(),o.diverged),Err(e)=>println!("nd {nd}: {e}")}}}
 let t=Instant::now(); simulate(&Params{seconds:0.5,..Params::default()}).unwrap(); println!("base {:.2} s",t.elapsed().as_secs_f64());
}
