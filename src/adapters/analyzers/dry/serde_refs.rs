//! Functions a serde field attribute names (`deserialize_with = "…"`), which
//! nothing else in the source calls.

/// Extract function names referenced by serde field attributes.
/// Operation: attribute parsing logic, no own calls.
pub(super) fn extract_serde_fn_refs(attrs: &[syn::Attribute]) -> Vec<String> {
    let mut refs = Vec::new();
    let push_fn_ref = |refs: &mut Vec<String>, s: String| {
        if let Some(name) = s.rsplit("::").next() {
            refs.push(name.to_string());
        }
        if s.contains("::") {
            refs.push(s);
        }
    };
    attrs
        .iter()
        .filter(|a| a.path().is_ident("serde"))
        .for_each(|attr| {
            let _ = attr.parse_nested_meta(|meta| {
                let is_fn_key = meta.path.is_ident("deserialize_with")
                    || meta.path.is_ident("serialize_with")
                    || meta.path.is_ident("default");
                if is_fn_key || meta.path.is_ident("with") {
                    if let Ok(value) = meta.value() {
                        if let Ok(lit) = value.parse::<syn::LitStr>() {
                            let s = lit.value();
                            if is_fn_key {
                                push_fn_ref(&mut refs, s);
                            } else {
                                refs.push(format!("{s}::serialize"));
                                refs.push(format!("{s}::deserialize"));
                                refs.extend(["serialize".into(), "deserialize".into()]);
                            }
                        }
                    }
                }
                Ok(())
            });
        });
    refs
}
