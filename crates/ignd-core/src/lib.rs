//! ignd-core: 파일 I/O 없는 물리 음향 엔진. G0 범위는 균일 장력 단일 원형 막이다.
#![forbid(unsafe_code)]

pub mod analysis;
pub mod bessel;
pub mod collision;
pub mod contact;
pub mod math;
pub mod membrane;
pub mod radiation;
pub mod render;
pub mod snare;
pub mod spec;
