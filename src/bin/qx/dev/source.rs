//! The QuenchCode sources of the tree, read from disk once per process.

/// A QuenchCode source, read from the tree once and cached for the process.
pub fn built_text(path: &str) -> Result<&'static str, String> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(&text) = cache.lock().expect("source cache").get(path) {
        return Ok(text);
    }
    let text = checked_text(&super::root().join(path).to_string_lossy())?;
    let text: &'static str = Box::leak(text.into_boxed_str());
    cache.lock().expect("source cache").insert(path.to_string(), text);
    Ok(text)
}

/// The text of the QuenchCode file `file`, which passes the reader's format check: a malformed kernel
/// form is named by file and line.
pub fn checked_text(file: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    ql::kernel::read(text.as_bytes()).map_err(|e| format!("{file}: {e}"))?;
    Ok(text)
}
