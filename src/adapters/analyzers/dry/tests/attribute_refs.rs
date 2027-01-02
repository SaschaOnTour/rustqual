//! What the parameters a test macro keeps in an attribute name: the
//! strategies read as code come on top of what any attribute gives, never in
//! its place.

use crate::adapters::analyzers::dry::attribute_refs::{attribute_refs, AttributeRefs};
use quote::ToTokens;

fn names(refs: &AttributeRefs) -> Vec<String> {
    let values = refs.values.iter().map(|v| v.to_token_stream().to_string());
    values.chain(refs.called.iter().cloned()).collect()
}

fn refs_of(attribute: &str) -> AttributeRefs {
    let item: syn::ItemFn = syn::parse_str(&format!("{attribute} fn t() {{}}")).unwrap();
    attribute_refs(&item.attrs[0].meta)
}

#[test]
fn the_strategies_of_a_test_add_to_what_its_parameters_name() {
    for params in [
        "xs: Map<usize, usize>",
        "x in small(), y: Shape",
        "#[allow(unused)] x in small()",
        "x in (0..5).prop_map(build)",
    ] {
        let kept = names(&refs_of(&format!("#[rustqual_test_parameters({params})]")));
        let plain = names(&refs_of(&format!("#[other_attribute({params})]")));
        let missing: Vec<&String> = plain.iter().filter(|n| !kept.contains(n)).collect();
        assert!(
            missing.is_empty(),
            "{params}: {missing:?} of {plain:?} lost in {kept:?}"
        );
    }
    let kept = names(&refs_of(
        "#[rustqual_test_parameters(x in (0..5).prop_map(build))]",
    ));
    assert!(
        kept.iter().any(|n| n.contains("prop_map (build)")),
        "{kept:?}"
    );
}
