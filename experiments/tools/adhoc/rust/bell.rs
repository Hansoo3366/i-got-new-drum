use ignd_core::{air::AirVolume, snare::{simulate, Params}};
use std::io::Write;
fn main(){ let tag=std::env::args().nth(1).unwrap();
 std::fs::create_dir_all("target/adhoc/bell").unwrap();
 std::thread::scope(|s|{ for (n,l,g) in [("nd4g",4usize,true),("nd8g",8,true),("nd4u",4,false),("nd8u",8,false)] { for on in [true,false]{ let tag=&tag; s.spawn(move||{
  let o=simulate(&Params{fs:96_000.0,seconds:0.4,strainer_on:on,air_volume:Some(AirVolume{inside:false,outside:true,margin_m:0.12,absorbing:true,layers:Some(l),graded:g}),..Params::default()}).unwrap();
  let mut f=std::fs::File::create(format!("target/adhoc/bell/{tag}_{n}_{}.f64",if on{"on"}else{"off"})).unwrap();
  for x in &o.pressure{f.write_all(&x.to_le_bytes()).unwrap();}});}}});}
