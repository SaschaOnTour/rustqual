//! How a call is written down for the call graph.

/// A call's path as the call graph keeps it: like `extract_call_name`,
/// with the arguments a type segment names (`G::<u16>::f` → `G<u16>::f`)
/// spelled as `extract_type_name` spells them, so it reads as that
/// function's qualified name. A function's own turbofish (`f::<u8>`) is
/// left out, it names no other function.
pub(super) fn spelled_call_name(expr: &syn::Expr) -> Option<String> {
    let syn::Expr::Path(syn::ExprPath { path, .. }) = expr else {
        return None;
    };
    let last = path.segments.len().saturating_sub(1);
    let spelled = path
        .segments
        .iter()
        .enumerate()
        .map(|(i, s)| match &s.arguments {
            syn::PathArguments::AngleBracketed(args) if i < last => {
                let args: Vec<String> = args
                    .args
                    .iter()
                    .map(|a| quote::quote!(#a).to_string())
                    .collect();
                format!("{}<{}>", s.ident, args.join(","))
            }
            _ => s.ident.to_string(),
        });
    Some(spelled.collect::<Vec<_>>().join("::"))
}

/// A recorded call without the arguments its type segments name
/// (`G<u16>::f` → `G::f`), as calls were recorded before they kept them:
/// what a call reaches where no function of those very arguments has it
/// (`G::<u8>::make` reaches `impl<T> G<T>`).
/// Operation: skipping what stands between angle brackets.
pub(crate) fn without_type_arguments(call: &str) -> String {
    let mut depth = 0usize;
    call.chars()
        .filter(|c| {
            let keep = depth == 0 && *c != '<';
            match c {
                '<' => depth += 1,
                '>' => depth = depth.saturating_sub(1),
                _ => {}
            }
            keep
        })
        .collect()
}
