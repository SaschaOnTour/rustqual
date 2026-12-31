//! TQ-005 against reports `cargo llvm-cov` wrote: each piece of logic is
//! asked at the code it waits for before it decides, not at its line.

use super::coverage_support::{pairs, tq_findings};
use super::json_export::{export, with_segments};

/// Where a library's functions start (name, line, 1-based column, runs),
/// and the segments `cargo llvm-cov` wrote for it.
type Report = (&'static [(&'static str, usize, usize, u64)], &'static str);

/// A condition in a block (`if {b}`) that ran: it is asked at `b`, not at the zero of `Some(0)` on the line of its `if`.
const BLOCK_CONDITION: &str = "pub fn q(a:bool,b:bool,x:u8)->Option<u8>{if a {\nSome(0) } else {Some(if\n{b}\n{x}else{0})}}\n#[test]fn check(){assert_eq!(q(false,true,1),Some(1));}\n";

/// What `cargo llvm-cov` wrote for `BLOCK_CONDITION`.
const BLOCK_CONDITION_REPORT: Report = (&[("q", 1, 1, 1), ("check", 5, 8, 1)], "[1,1,1,true,true,false],[1,41,0,false,false,false],[1,45,1,true,true,false],[1,46,0,false,false,false],[2,1,0,true,true,false],[2,8,0,false,false,false],[3,2,1,true,true,false],[3,3,0,false,false,false],[4,2,1,true,true,false],[4,3,0,false,false,false],[4,9,0,true,true,false],[4,10,0,false,false,false],[4,13,1,true,true,false],[4,14,0,false,false,false],[5,8,1,true,true,false],[5,18,0,false,false,false],[5,19,1,true,true,false],[5,29,0,false,false,false],[5,30,1,true,true,false],[5,31,1,true,false,false],[5,32,1,true,true,false],[5,37,1,true,false,false],[5,45,0,false,false,false],[5,46,1,true,true,false],[5,53,0,false,false,false],[5,55,1,true,true,false],[5,56,0,false,false,false]");

/// A condition in a block that never ran (`{a}` in a branch never taken), though its line ran.
const BLOCK_NEVER: &str = "pub fn q(t:bool,a:bool,b:bool,x:u8)->Option<u8>{if t {Some(if {a}{x}else{0})}else{None}}\n#[test]fn check(){assert_eq!(q(false,true,true,1).is_some(),false);}\n";

/// What `cargo llvm-cov` wrote for `BLOCK_NEVER`.
const BLOCK_NEVER_REPORT: Report = (&[("q", 1, 1, 1), ("check", 2, 8, 1)], "[1,1,1,true,true,false],[1,48,0,false,false,false],[1,52,1,true,true,false],[1,53,0,false,false,false],[1,64,0,true,true,false],[1,65,0,false,false,false],[1,67,0,true,true,false],[1,68,0,false,false,false],[1,74,0,true,true,false],[1,75,0,false,false,false],[1,83,1,true,true,false],[1,87,0,false,false,false],[1,88,1,true,true,false],[1,89,0,false,false,false],[2,8,1,true,true,false],[2,18,0,false,false,false],[2,19,1,true,true,false],[2,29,0,false,false,false],[2,30,1,true,true,false],[2,31,1,true,false,false],[2,32,1,true,true,false],[2,37,1,true,false,false],[2,38,1,true,true,false],[2,42,1,true,false,false],[2,60,0,false,false,false],[2,61,1,true,true,false],[2,66,0,false,false,false],[2,68,1,true,true,false],[2,69,0,false,false,false]");

/// `x? + 1` where `x` was always `None`: the addition is asked at its right operand, which never ran, not at `x`, which did.
const AFTER_AN_EXIT: &str = "pub fn q(x:Option<u8>,flag:bool)->Option<u8>{\nlet y=x?\n + 1;\nSome(y)\n}\n#[test]fn check(){assert_eq!(q(None,true).is_some(),false);}\n";

/// What `cargo llvm-cov` wrote for `AFTER_AN_EXIT`.
const AFTER_AN_EXIT_REPORT: Report = (&[("q", 1, 1, 1), ("check", 6, 8, 1)], "[1,1,1,true,true,false],[1,45,0,false,false,false],[2,7,1,true,true,false],[2,8,1,true,true,false],[2,9,0,false,false,false],[3,4,0,true,true,false],[3,5,0,false,false,false],[4,1,0,true,true,false],[4,8,0,false,false,false],[5,1,1,true,true,false],[5,2,0,false,false,false],[6,8,1,true,true,false],[6,18,0,false,false,false],[6,19,1,true,true,false],[6,29,0,false,false,false],[6,30,1,true,true,false],[6,31,1,true,false,false],[6,52,0,false,false,false],[6,53,1,true,true,false],[6,58,0,false,false,false],[6,60,1,true,true,false],[6,61,0,false,false,false]");

/// `x? > 1` where `x` was always `None`: the comparison never ran.
const COMPARED_AFTER_AN_EXIT: &str = "pub fn q(x:Option<u8>,flag:bool)->Option<u8>{\nif x?\n > 1 {Some(2)}else{Some(1)}\n}\n#[test]fn check(){assert_eq!(q(None,true).is_some(),false);}\n";

/// What `cargo llvm-cov` wrote for `COMPARED_AFTER_AN_EXIT`.
const COMPARED_AFTER_AN_EXIT_REPORT: Report = (&[("q", 1, 1, 1), ("check", 5, 8, 1)], "[1,1,1,true,true,false],[1,45,0,false,false,false],[2,4,1,true,true,false],[2,5,1,true,true,false],[2,6,0,false,false,false],[3,4,0,true,true,false],[3,5,0,false,false,false],[3,7,0,true,true,false],[3,14,0,false,false,false],[3,20,0,true,true,false],[3,27,0,false,false,false],[4,1,1,true,true,false],[4,2,0,false,false,false],[5,8,1,true,true,false],[5,18,0,false,false,false],[5,19,1,true,true,false],[5,29,0,false,false,false],[5,30,1,true,true,false],[5,31,1,true,false,false],[5,52,0,false,false,false],[5,53,1,true,true,false],[5,58,0,false,false,false],[5,60,1,true,true,false],[5,61,0,false,false,false]");

/// TQ-005 over `lib` with `report`.
fn judged(lib: &str, (functions, segments): Report) -> Vec<(String, String)> {
    tq_findings(
        lib,
        &export(&[with_segments("src/lib.rs", functions, segments)]),
    )
}

/// What ran is no finding, though a zero of other code stands on its line.
#[test]
fn logic_that_ran_is_tested() {
    assert_eq!(judged(BLOCK_CONDITION, BLOCK_CONDITION_REPORT), pairs(&[]));
}

/// What never ran is untested, though its line ran or the code it starts
/// with did.
#[test]
fn logic_that_never_ran_is_untested() {
    let untested = pairs(&[("untested_logic", "q")]);
    for (lib, report) in [
        (BLOCK_NEVER, BLOCK_NEVER_REPORT),
        (AFTER_AN_EXIT, AFTER_AN_EXIT_REPORT),
        (COMPARED_AFTER_AN_EXIT, COMPARED_AFTER_AN_EXIT_REPORT),
    ] {
        assert_eq!(judged(lib, report), untested, "{lib}");
    }
}
