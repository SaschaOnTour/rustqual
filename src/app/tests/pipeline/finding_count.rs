//! The total a run reports is the number of findings it lists: a function over
//! two limits and a module over two are counted per finding, not per item.
use crate::adapters::report::findings_list::collect_all_findings;

#[test]
fn the_total_is_the_number_of_findings_listed() {
    let mut config = crate::config::Config::default();
    config.complexity.max_cognitive = 1;
    config.complexity.max_cyclomatic = 1;
    config.coupling.max_fan_out = 1;
    config.coupling.max_instability = 0.5;
    config.coupling.check_sdp = false;
    let branchy =
        "pub fn pick(a: bool, b: bool) -> u8 { if a { if b { 1 } else { 2 } } else { 3 } }";
    let files = [
        ("a.rs", "use crate::b::B; pub struct A;".to_string()),
        (
            "b.rs",
            "use crate::p::P; use crate::q::Q; pub struct B;".into(),
        ),
        ("x.rs", "use crate::a::A; pub struct X;".into()),
        ("p.rs", format!("pub struct P;\n{branchy}")),
        ("q.rs", "pub struct Q;".into()),
    ];
    let parse = |(path, code): &(&str, String)| {
        let syntax = syn::parse_file(code).unwrap();
        (path.to_string(), code.clone(), syntax)
    };
    let result = crate::app::pipeline::run_analysis(files.iter().map(parse).collect(), &config);
    let summary = &result.summary;
    assert_eq!(summary.complexity_warnings, 2, "cognitive and cyclomatic");
    assert_eq!(summary.coupling_warnings, 2, "fan-out and instability of b");
    let listed = collect_all_findings(&result);
    assert_eq!(summary.total_findings(), listed.len(), "{listed:#?}");
}
