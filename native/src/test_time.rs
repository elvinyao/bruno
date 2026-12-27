//! Test helper: upper bounds on elapsed time, scaled for slow machines.
/// How much slower than a developer machine the test machine may be:
/// `BRUNO_TEST_TIME_SCALE` (default 1). Every upper bound a test puts on
/// elapsed time is multiplied by it, and nothing else; CI sets it for
/// its slower, shared runners.
pub fn time_scale() -> f64 {
    std::env::var("BRUNO_TEST_TIME_SCALE")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.)
        .unwrap_or(1.)
}

/// `bound` multiplied by [`time_scale`].
pub fn scaled(bound: std::time::Duration) -> std::time::Duration {
    bound.mul_f64(time_scale())
}

/// [`scaled`], but always under `broken`: the time that would mean the
/// behaviour a bound checks is broken (a delay waited twice, a request
/// served one after the other), so scaling never hides that.
pub fn scaled_below(
    bound: std::time::Duration,
    broken: std::time::Duration,
) -> std::time::Duration {
    scaled(bound).min(broken)
}
