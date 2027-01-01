//! Which item an annotation stands above.

use std::collections::HashMap;

use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use crate::adapters::shared::item_shape::item_ident;
use crate::domain::{InnerItem, MarkerSpot};

/// The lines of one item.
struct ItemLines {
    /// Where it begins, attributes and doc comments included: line and column.
    start: usize,
    start_column: usize,
    /// Where its name is, or what stands for one: line and column.
    header: usize,
    header_column: usize,
    end: usize,
    end_column: usize,
    /// How many blocks it is declared in: more than its own for an item in a
    /// function's body.
    depth: usize,
    /// Whether it holds functions measured on their own: an `fn`, `impl`,
    /// trait or module.
    holds_functions: bool,
}

/// The items of a file, methods and fields included, and its lines, to place annotations.
pub(super) struct Places<'a> {
    lines: Vec<&'a str>,
    block_ends: HashMap<usize, usize>,
    /// In source order, an outer item before those in it.
    items: Vec<ItemLines>,
}

impl<'a> Places<'a> {
    /// Operation: two collections, own calls in closures.
    pub(super) fn of(source: &'a str, syntax: &syn::File) -> Self {
        let mut places = Self {
            lines: source.lines().collect(),
            block_ends: compute_comment_block_ends(source),
            items: Vec::new(),
        };
        let walk = |places: &mut Self| ItemWalk(&mut places.items, 0).visit_file(syntax);
        walk(&mut places);
        places
    }

    /// The spot of an annotation on `line`: it belongs to the item that begins
    /// directly below its comment block, and ends with it. Above a statement it
    /// belongs to the item around it, up to the next one.
    /// Operation: three lookups over the items, own call in a closure.
    pub(super) fn spot(&self, annotation: usize) -> MarkerSpot {
        let line = self
            .block_ends
            .get(&annotation)
            .copied()
            .unwrap_or(annotation);
        let code = || self.next_code(line);
        let Some(start) = code() else {
            return MarkerSpot {
                last: line,
                annotation,
                ..MarkerSpot::at(line)
            };
        };
        let mut items = self.items.iter();
        let below = items.find(|item| (item.start..=item.header).contains(&start));
        let around = || {
            let around = |item: &&ItemLines| (item.start..=item.end).contains(&start);
            self.items.iter().rfind(around)
        };
        let header = below.map_or(start, |item| item.header);
        let up_to_the_next = || {
            let end = around().map_or(usize::MAX, |item| item.end);
            let next = self.items.iter().find(|item| item.start > start);
            next.map_or(end, |item| end.min(item.start - 1))
        };
        let inner_items = |of: &ItemLines| {
            let (from, to) = ((of.header, of.header_column), (of.end, of.end_column));
            let in_body = |item: &&ItemLines| {
                let inside =
                    (item.start, item.start_column) > from && (item.end, item.end_column) <= to;
                inside && item.depth > of.depth && item.holds_functions
            };
            let region = |item: &ItemLines| InnerItem {
                start: (item.start, item.start_column),
                end: (item.end, item.end_column),
            };
            self.items.iter().filter(in_body).map(region).collect()
        };
        MarkerSpot {
            inner_items: below.map(inner_items).unwrap_or_default(),
            line,
            annotation,
            start: below.map_or(start, |item| item.start.max(line + 1)),
            header,
            header_column: below.map(|item| item.header_column),
            last: below.map_or_else(up_to_the_next, |item| item.end),
            end_column: below.map(|item| item.end_column),
        }
    }

    /// The first line after `line` with code on it, behind a comment or not.
    /// Operation: scan with one state, no own calls.
    fn next_code(&self, line: usize) -> Option<usize> {
        const OPEN: &str = "/*";
        const CLOSE: &str = "*/";
        let mut depth = 0_usize;
        let mut is_code = |text: &str| {
            let mut text = text.trim_start();
            while depth > 0 || text.starts_with(OPEN) {
                let delimiters = [text.find(OPEN), text.find(CLOSE)];
                let Some(at) = delimiters.into_iter().flatten().min() else {
                    return false;
                };
                let opens = text[at..].starts_with(OPEN);
                depth = if opens { depth + 1 } else { depth - 1 };
                text = text[at + OPEN.len()..].trim_start();
            }
            !(text.is_empty() || text.starts_with("//"))
        };
        let mut below = self.lines.iter().skip(line);
        below.position(|text| is_code(text)).map(|at| line + at + 1)
    }
}

/// Map 1-based line number → last line of its contiguous `//`-comment
/// block. A block is a run of lines whose `trim_start()` begins with
/// `//`; any other line (code, blank) terminates the block. Used to
/// count an annotation from the block's end, so a rationale of any length may
/// follow it. Lines outside any comment block are absent from the map.
/// Operation: linear scan with run detection.
fn compute_comment_block_ends(source: &str) -> HashMap<usize, usize> {
    let mut map = HashMap::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim_start().starts_with("//") {
            let start = i;
            let mut end = i;
            while end + 1 < lines.len() && lines[end + 1].trim_start().starts_with("//") {
                end += 1;
            }
            for j in start..=end {
                map.insert(j + 1, end + 1);
            }
            i = end + 1;
        } else {
            i += 1;
        }
    }
    map
}

/// Collects the lines of every item.
/// The second field is how many blocks the walk is in.
struct ItemWalk<'a>(&'a mut Vec<ItemLines>, usize);

impl ItemWalk<'_> {
    /// Operation: span projection, no own calls.
    fn push(&mut self, node: &impl Spanned, header: proc_macro2::Span) {
        self.push_item(node, header, false);
    }

    /// `push` for an item that may hold functions of its own.
    /// Operation: span projection, no own calls.
    fn push_item(&mut self, node: &impl Spanned, header: proc_macro2::Span, holds_functions: bool) {
        let span = node.span();
        self.0.push(ItemLines {
            start: span.start().line,
            start_column: span.start().column,
            header: header.start().line,
            header_column: header.start().column,
            end: span.end().line,
            end_column: span.end().column,
            depth: self.1,
            holds_functions,
        });
    }
}

/// What stands for the name of an item: its name, if it has one.
/// Operation: dispatch over the item kinds without a name, own call in the
/// closure.
fn header_of(item: &syn::Item) -> proc_macro2::Span {
    let ident = || item_ident(item).map(|ident| ident.span());
    ident().unwrap_or_else(|| match item {
        syn::Item::Impl(node) => node.self_ty.span(),
        syn::Item::Use(node) => node.use_token.span,
        syn::Item::Macro(node) => node.mac.path.span(),
        syn::Item::ForeignMod(node) => node.abi.extern_token.span,
        other => other.span(),
    })
}

/// The same walk for the members of an `impl`, a trait and an `extern` block.
macro_rules! member_visits {
    ($($visit:ident($kind:ident: $($named:ident)+),)+) => {
        $(fn $visit(&mut self, node: &'ast syn::$kind) {
            let header = match node {
                syn::$kind::Fn(item) => item.sig.ident.span(),
                syn::$kind::Macro(item) => item.mac.path.span(),
                $(syn::$kind::$named(item) => item.ident.span(),)+
                other => other.span(),
            };
            self.push(node, header);
            visit::$visit(self, node);
        })+
    };
}

impl<'ast> Visit<'ast> for ItemWalk<'_> {
    fn visit_block(&mut self, node: &'ast syn::Block) {
        self.1 += 1;
        visit::visit_block(self, node);
        self.1 -= 1;
    }

    fn visit_item(&mut self, node: &'ast syn::Item) {
        use syn::Item::{Fn, Impl, Mod, Trait};
        let holds_functions = matches!(node, Fn(_) | Impl(_) | Trait(_) | Mod(_));
        self.push_item(node, header_of(node), holds_functions);
        visit::visit_item(self, node);
    }

    /// A field may carry a marker of its own.
    fn visit_field(&mut self, node: &'ast syn::Field) {
        if let Some(name) = &node.ident {
            self.push(node, name.span());
        }
        visit::visit_field(self, node);
    }

    member_visits! {
        visit_impl_item(ImplItem: Const Type),
        visit_trait_item(TraitItem: Const Type),
        visit_foreign_item(ForeignItem: Static Type),
    }
}
