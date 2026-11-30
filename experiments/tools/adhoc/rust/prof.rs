use ignd_core::{air::AirVolume, snare::{simulate, Params}};
fn main(){ for _ in 0..6 { simulate(&Params{seconds:0.5,air_volume:Some(AirVolume{inside:false,outside:true,margin_m:0.12,absorbing:true,layers:Some(4),graded:true}),..Params::default()}).unwrap(); } }
