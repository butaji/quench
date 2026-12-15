/// The last `//# sourceMappingURL=` (or `/*# … */`) comment's URL in `source`.
pub(super) fn source_mapping_url(source: &str) -> Option<&str> {
    const MARKER: &str = "sourceMappingURL=";
    let mut found = None;
    let mut rest = source;
    while let Some(index) = rest.find("#") {
        let (before, after) = rest.split_at(index);
        let after = &after[1..];
        let introduced = before.ends_with("//") || before.ends_with("/*");
        let spaced = after.trim_start();
        if introduced && spaced.len() < after.len() {
            if let Some(url) = spaced.strip_prefix(MARKER) {
                let end = url.find(char::is_whitespace).unwrap_or(url.len());
                if end > 0 {
                    found = Some(&url[..end]);
                }
            }
        }
        rest = after;
    }
    found
}

/// Node's `lineLengths(content)`: each line's UTF-16 length, lines ending at `\n`, U+2028
/// or U+2029 (a `\r` stays in its line).
pub(super) fn line_lengths(source: &str) -> Vec<f64> {
    let mut lengths = Vec::new();
    let mut length = 0usize;
    for character in source.chars() {
        if matches!(character, '\n' | '\u{2028}' | '\u{2029}') {
            lengths.push(length as f64);
            length = 0;
        } else {
            length += character.len_utf16();
        }
    }
    lengths.push(length as f64);
    lengths
}

/// The source map `url` names relative to the module at `module_url`, with its sources
/// made absolute (Node's `sourcesToAbsolute`), as JSON.
pub(super) fn source_map_data(module_url: &url::Url, url: &str) -> Option<String> {
    let mut map: serde_json::Value = match url::Url::parse(url) {
        Ok(parsed) if parsed.scheme() == "data" => data_url_json(&parsed)?,
        Ok(_) => return None,
        Err(_) => {
            let path = module_url.join(url).ok()?.to_file_path().ok()?;
            serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?
        }
    };
    sources_absolute(&mut map, module_url)?;
    map.as_object_mut()?.insert(
        "sourceRoot".into(),
        serde_json::Value::String(String::new()),
    );
    serde_json::to_string(&map).ok()
}

/// The JSON a `data:application/json` source map URL carries, plain or base64.
fn data_url_json(parsed: &url::Url) -> Option<serde_json::Value> {
    let (format, data) = parsed.path().split_once(',')?;
    let mut parts = format.split(';');
    if parts.next() != Some("application/json") {
        return None;
    }
    let text = if format.split(';').next_back() == Some("base64") {
        use base64::Engine;
        String::from_utf8(
            base64::engine::general_purpose::STANDARD
                .decode(data)
                .ok()?,
        )
        .ok()?
    } else {
        data.to_owned()
    };
    serde_json::from_str(&text).ok()
}

/// Prefix each source with the map's `sourceRoot` and resolve it against `module_url`.
fn sources_absolute(map: &mut serde_json::Value, module_url: &url::Url) -> Option<()> {
    let root = map
        .get("sourceRoot")
        .and_then(|root| root.as_str())
        .unwrap_or_default()
        .to_owned();
    let sources = map.get_mut("sources")?.as_array_mut()?;
    for source in sources.iter_mut() {
        let relative = format!("{root}{}", source.as_str()?);
        *source = serde_json::Value::String(module_url.join(&relative).ok()?.to_string());
    }
    Some(())
}
