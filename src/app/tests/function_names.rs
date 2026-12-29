//! The name a finding shows for its function comes from the analysed function
//! whose name stands where the finding says, whatever the check calls it.
use crate::adapters::analyzers::iosp::test_support::make_result;
use crate::adapters::analyzers::iosp::{Classification, FunctionAnalysis};
use crate::app::projection::FunctionNames;
use crate::domain::FunctionPlace;

/// An analysed function `qualified`, its name at lib.rs:`line`:`column`.
fn named(qualified: &str, line: usize, column: usize) -> FunctionAnalysis {
    let bare = qualified.rsplit("::").next().unwrap_or(qualified);
    FunctionAnalysis {
        file: "lib.rs".into(),
        line,
        column,
        qualified_name: qualified.into(),
        ..make_result(bare, Classification::Trivial)
    }
}

fn at(line: usize, column: usize) -> FunctionPlace {
    FunctionPlace::new("lib.rs", line, column)
}

/// A check's own spelling gives way to the analysis's: `Foo<T>::alpha` for
/// the dead-code check's `Foo::alpha`, `B::q` for the bare `q` of a test.
#[test]
fn the_place_gives_the_analysis_name() {
    let names = FunctionNames::new(&[named("Foo<T>::alpha", 3, 7), named("B::q", 5, 9)]);
    assert_eq!(names.of(&at(3, 7), "Foo::alpha"), "Foo<T>::alpha");
    assert_eq!(names.of(&at(5, 9), "q"), "B::q");
}

/// Two functions on one line are told apart by the column of their name.
#[test]
fn two_functions_on_one_line_keep_their_names() {
    let names = FunctionNames::new(&[named("A::h", 3, 12), named("B::h", 3, 40)]);
    assert_eq!(names.of(&at(3, 12), "h"), "A::h");
    assert_eq!(names.of(&at(3, 40), "h"), "B::h");
}

/// Where no analysed function stands, the check's own spelling is kept; a
/// place in another file or on another line is another place.
#[test]
fn without_a_function_there_the_own_spelling_stays() {
    let names = FunctionNames::new(&[named("A::h", 3, 12)]);
    assert_eq!(names.of(&at(4, 12), "gone"), "gone");
    assert_eq!(names.of(&at(3, 13), "gone"), "gone");
    let elsewhere = FunctionPlace::new("other.rs", 3, 12);
    assert_eq!(names.of(&elsewhere, "gone"), "gone");
    assert_eq!(names.find(&at(4, 12)), None);
}

/// Functions a macro wrote can share a place: one name there is still that
/// name (one method under two `cfg`s), two names do not say which.
#[test]
fn a_shared_place_names_a_function_only_if_its_name_is_one() {
    let twins = FunctionNames::new(&[named("Foo<T>::z", 3, 7), named("Foo<T>::z", 3, 7)]);
    assert_eq!(twins.of(&at(3, 7), "Foo::z"), "Foo<T>::z");
    let written = FunctionNames::new(&[named("A::f", 3, 7), named("B::f", 3, 7)]);
    assert_eq!(written.of(&at(3, 7), "f"), "f");
    assert_eq!(written.find(&at(3, 7)), None);
}
