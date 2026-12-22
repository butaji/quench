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
    let file = super::root().join(path);
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let text: &'static str = Box::leak(text.into_boxed_str());
    cache.lock().expect("source cache").insert(path.to_string(), text);
    Ok(text)
}

/// Every QuenchCode source under qc/, path-sorted, cached for the process.
pub fn built_files() -> &'static [(&'static str, &'static str)] {
    use std::sync::OnceLock;
    static FILES: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    FILES.get_or_init(|| {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("read qc source directory") {
                let path = entry.expect("read qc source entry").path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|x| x == "qc") {
                    out.push(path);
                }
            }
        }
        let mut paths = Vec::new();
        for dir in ["qc"] {
            walk(&super::root().join(dir), &mut paths);
        }
        let root = super::root();
        let mut rels: Vec<String> = paths
            .into_iter()
            .map(|p| p.strip_prefix(root).unwrap_or(&p).to_string_lossy().into_owned())
            .collect();
        rels.sort();
        rels.into_iter()
            .map(|rel| {
                let text = built_text(&rel).expect("read qc source");
                (Box::leak(rel.into_boxed_str()) as &'static str, text)
            })
            .collect()
    })
}
