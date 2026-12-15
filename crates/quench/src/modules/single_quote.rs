//! The single-quoted form of a text, as Node's messages write a value: `'…'`, each `'` in it escaped as `\'`.

/// `text` in single quotes, with each `'` escaped as `\'`.
pub(crate) fn single_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "\\'"))
}
