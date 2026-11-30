use ignd_core::{air::AirVolume, snare::{simulate, Params}};
use std::time::Instant;
fn main(){ let b=Params{fs:96_000.0,seconds:0.12,..Params::default()};
 for (n,a) in [("A0",None),("A2",Some((None,false,false))),("C4",Some((Some(4usize),false,true))),("C8",Some((Some(8),false,true)))] {
  let p=Params{air_volume:a.map(|(l,g,w)|AirVolume{inside:false,outside:true,margin_m:0.12,absorbing:true,layers:l,graded:g,wall_mass:w}),..b};
  let v:Vec<String>=(0..3).map(|_|{let t=Instant::now();simulate(&p).unwrap();format!("{:.2}",t.elapsed().as_secs_f64())}).collect(); println!("{n}: {} s",v.join(" ")); } }
