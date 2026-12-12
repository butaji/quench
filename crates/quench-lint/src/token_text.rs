//! Token text, the one way the redundancy detectors spell syntax so they can compare it: equal
//! code spells equal text, and each detector chooses only which spelling its question needs.

use std::collections::HashSet;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::ToTokens;

/// A node's tokens separated by spaces, as `proc_macro2` prints them.
pub fn spelling(node: &impl ToTokens) -> String {
    node.to_token_stream().to_string()
}

/// `spelling` without whitespace, so a run of tokens can be searched for as text.
pub fn compact(node: &impl ToTokens) -> String {
    spelling(node)
        .chars()
        .filter(|unit| !unit.is_whitespace())
        .collect()
}

/// Appends a canonical spelling of `tokens` to `text` and returns how many tokens it held. Each
/// identifier in `locals` is qualified by `file`: such a name may resolve differently from a
/// token-identical one in another file.
pub fn flatten(
    tokens: TokenStream,
    locals: &HashSet<String>,
    file: &str,
    text: &mut String,
) -> usize {
    tokens
        .into_iter()
        .map(|token| match token {
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Brace => ("{", "}"),
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::None => ("", ""),
                };
                text.push_str(open);
                let inner = flatten(group.stream(), locals, file, text);
                text.push_str(close);
                inner + 1
            }
            TokenTree::Ident(ident) if locals.contains(&ident.to_string()) => {
                text.push_str(&format!("{ident}@{file} "));
                1
            }
            other => {
                text.push_str(&other.to_string());
                text.push(' ');
                1
            }
        })
        .sum()
}
