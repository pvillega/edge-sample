#![macro_use]
#[cfg(test)]

macro_rules! assert_delta {
    ($x:expr, $y:expr, $d:expr) => {
        let (x, y, d) = ($x, $y, $d);
        // written as !(.. < d) so that NaN fails the assertion too
        if !(f32::abs(x - y) < d) {
            panic!("assert_delta failed: |{} - {}| is not below {}", x, y, d);
        }
    }
}
