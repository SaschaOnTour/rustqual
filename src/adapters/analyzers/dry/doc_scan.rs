//! Reading a doc comment line by line.
//!
//! A doc comment reaches `syn` as one `#[doc = "…"]` attribute **per line**, so
//! whether a line sits inside a ``` fence is only knowable by remembering what
//! came before it — a small state machine, and the reason this is a type rather
//! than a function.
//!
//! The distinction it draws is what makes doc comments usable as evidence at
//! all: inside a fence the text is code `cargo test` compiles and runs, so every
//! name in it is a real (test) reference; outside one it is prose, where only a
//! bracketed intra-doc link names something.

use crate::adapters::shared::text_names::{code_names, doc_fence, doc_link_names};

/// What one doc line contributes.
pub(crate) enum DocLine {
    /// The fence marker itself — it names nothing.
    Fence,
    /// Code inside a fence: a test reference, whatever the documented item is.
    Example(Vec<String>),
    /// Prose: only its intra-doc link targets, which document the API.
    Prose(Vec<String>),
}

/// Tracks whether the doc lines currently arriving are inside a fence.
#[derive(Default)]
pub(crate) struct DocScanner {
    /// The mark that opened the fence.
    fence: Option<(char, usize)>,
}

impl DocScanner {
    /// Read one line, updating the fence state. Only the mark that opened a
    /// fence closes it, at least as long. An unclosed fence leaks into
    /// the next item — over-collection, the safe direction, and broken docs to
    /// begin with.
    /// Operation: fence toggle + mode dispatch, own calls in the arms.
    pub(crate) fn line(&mut self, text: &str) -> DocLine {
        match (self.fence, doc_fence(text)) {
            (None, Some(fence)) => {
                self.fence = Some(fence);
                DocLine::Fence
            }
            (Some((mark, length)), Some((other, long))) if mark == other && long >= length => {
                self.fence = None;
                DocLine::Fence
            }
            (Some(_), _) => DocLine::Example(code_names(text)),
            (None, None) => DocLine::Prose(doc_link_names(text)),
        }
    }
}
