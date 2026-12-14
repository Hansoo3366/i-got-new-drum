//! 초월함수 래퍼 (5.3절). ignd-core의 모든 초월함수는 여기를 거친다.
pub const PI: f64 = core::f64::consts::PI;

pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}
pub fn exp(x: f64) -> f64 {
    libm::exp(x)
}
pub fn sqrt(x: f64) -> f64 {
    libm::sqrt(x)
}
/// 자연로그
pub fn ln(x: f64) -> f64 {
    libm::log(x)
}
pub fn log10(x: f64) -> f64 {
    libm::log10(x)
}
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}
pub fn hypot(x: f64, y: f64) -> f64 {
    libm::hypot(x, y)
}
/// 제1종 베셀 함수 J_m(x)
pub fn jn(m: i32, x: f64) -> f64 {
    libm::jn(m, x)
}
