//! What a coupling breach reads like in every report.
use crate::domain::findings::{CouplingBreach, CouplingLimit};

#[test]
fn a_breach_names_its_limit_value_and_maximum() {
    let read = |limit, value, max| CouplingBreach { limit, value, max }.describe();
    assert_eq!(
        read(CouplingLimit::Instability, 0.8333, 0.8),
        "instability 0.83 (max 0.80)"
    );
    assert_eq!(read(CouplingLimit::FanIn, 7.0, 5.0), "fan-in 7 (max 5)");
    assert_eq!(
        read(CouplingLimit::FanOut, 13.0, 12.0),
        "fan-out 13 (max 12)"
    );
}

/// A value over the limit does not read as equal to it: as many digits as it
/// takes, up to seven, where a limit set to more decimals still ties.
#[test]
fn a_breach_shows_the_digits_that_tell_value_and_limit_apart() {
    let read = |value, max| {
        let limit = CouplingLimit::Instability;
        CouplingBreach { limit, value, max }.describe()
    };
    assert_eq!(read(37.0 / 46.0, 0.8), "instability 0.804 (max 0.800)");
    assert_eq!(read(1.0 / 3.0, 0.33), "instability 0.333 (max 0.330)");
    assert_eq!(read(2.0 / 3.0, 0.666), "instability 0.667 (max 0.666)");
    assert_eq!(
        read(0.8000001, 0.8),
        "instability 0.8000001 (max 0.8000000)"
    );
    let closer = read(0.80000004, 0.8);
    assert_eq!(closer, "instability 0.8000000 (max 0.8000000)");
}
