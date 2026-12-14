//! ignd-core: 파일 I/O 없는 물리 음향 엔진. G0 단일 막과 G1 스네어(두 막, 공기, 와이어).
#![forbid(unsafe_code)]

pub mod air;
pub mod analysis;
pub mod bessel;
pub mod collision;
pub mod compare;
pub mod contact;
pub mod guard;
pub mod hill_climb;
pub mod math;
pub mod membrane;
pub mod mic;
pub mod performance;
pub mod radiation;
pub mod render;
pub mod resample;
pub mod room;
pub mod snare;
pub mod snare_render;
pub mod snare_spec;
pub mod spec;
pub mod tension;
mod wires;
