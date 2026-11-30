//! 베셀 함수 영점의 수치 계산.
use crate::math::jn;

fn bisect(m: i32, mut lo: f64, mut hi: f64) -> f64 {
    let sign_lo = jn(m, lo) > 0.0;
    // 이웃한 부동소수점 값까지 좁힌다.
    loop {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            return mid;
        }
        if (jn(m, mid) > 0.0) == sign_lo {
            lo = mid;
        } else {
            hi = mid;
        }
    }
}

/// `x_max` 이하인 J_m의 양의 영점을 오름차순으로 구한다.
///
/// 첫 영점은 m보다 크고 이웃 영점 간격은 항상 3보다 크므로, 간격 1 주사로는
/// 영점을 놓치지 않는다.
pub fn zeros_up_to(m: i32, x_max: f64) -> Vec<f64> {
    let mut zeros = Vec::new();
    let mut lo = f64::from(m).max(0.5);
    let mut f_lo = jn(m, lo);
    while lo < x_max {
        let hi = lo + 1.0;
        let f_hi = jn(m, hi);
        if (f_lo > 0.0) != (f_hi > 0.0) {
            let z = bisect(m, lo, hi);
            if z <= x_max {
                zeros.push(z);
            }
        }
        lo = hi;
        f_lo = f_hi;
    }
    zeros
}
