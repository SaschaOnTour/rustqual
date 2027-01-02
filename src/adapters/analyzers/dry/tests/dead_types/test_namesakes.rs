//! A type of test code owns no production code: what production attributes
//! to its name belongs to another type of that name.

use super::detect;
use crate::adapters::analyzers::dry::dead_types::DeadTypeKind;

const PRODUCTION: &str = "struct Needed;
const SIZE: u8 = 3;
trait Ext { fn do_x(&self) -> u8; }
impl Ext for Vec<u8> { fn do_x(&self) -> u8 { let _value = Needed; SIZE } }
// qual:api
pub fn run() -> u8 { vec![1u8].do_x() }
#[test] fn check() { assert_eq!(run(), 3); }
";

fn found(test_module: &str) -> Vec<(String, DeadTypeKind)> {
    let found = detect(&format!("{PRODUCTION}{test_module}"));
    found.into_iter().map(|w| (w.name, w.kind)).collect()
}

#[test]
fn a_test_type_named_like_a_foreign_one_takes_no_production_impl() {
    let unused = vec![("Vec".to_string(), DeadTypeKind::Unused)];
    assert_eq!(found("#[cfg(test)] mod t { struct Vec; }"), unused);
    let used = "#[cfg(test)] mod t { struct Vec; #[test] fn ok() { let _v = Vec; } }";
    assert_eq!(found(used), []);
}

#[test]
fn a_type_a_test_only_block_declares_is_test_code() {
    let code = "pub fn q(x: u8) {
        #[cfg(test)] { struct Fixture { v: u8 } let y = Fixture { v: x }; assert!(y.v > 0); }
        let _ = #[cfg(test)] { struct Other; Other };
    }
    #[test] fn go() { q(2); }
    // qual:api
    pub fn run() { q(1) }";
    assert_eq!(detect(code).len(), 0, "{:?}", detect(code));
}
