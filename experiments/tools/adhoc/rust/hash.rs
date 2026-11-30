use ignd_core::snare::*;
fn main(){ for on in [false,true]{ for v in [1.0,5.0,10.0]{
 let o=simulate(&Params{strainer_on:on,speed_m_s:v,..Params::default()}).unwrap();
 let mut h:u64=1469598103934665603; for x in o.pressure.iter().chain(&o.batter_volume).chain(&o.resonant_volume){ h=(h^x.to_bits()).wrapping_mul(1099511628211);} println!("{on} {v} {h:016x} contacts {}",o.wire_contacts);} } }
