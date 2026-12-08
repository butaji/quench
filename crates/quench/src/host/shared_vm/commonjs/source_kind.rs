//! Parse-goal policy: which goal (script or module) a file's extension, package scope or text declares, and the source text helpers.

use super::*;

/// Node's explicit extension/package parse-goal policy, before guest execution.
///
/// Detection-first on purpose, for the callers that need the goal before any VM exists: the
/// entry (`shared_run`) chooses between two different programs (an ES module main or the
/// CommonJS entry), and the ESM graph (`module_source`) chooses between the module's own
/// source and a CommonJS facade. Compile-first would change which program runs there. The
/// CommonJS loader itself is compile-first (`execute_module`, `failed_wrapper_goal`).
pub(crate) fn source_kind(path: &Path) -> Result<quench_runtime::SourceKind, String> {
    let path = real_path_for_kind(path)?;
    source_kind_of_real(&path)
}

/// The path whose package scope decides `path`'s goal: `.js`, `.ts` or an extensionless file
/// asks its package scope, which is its real path's.
pub(super) fn real_path_for_kind(path: &Path) -> Result<std::borrow::Cow<'_, Path>, String> {
    if matches!(
        path.extension().and_then(|extension| extension.to_str()),
        Some("js") | None
    ) || TypeScriptFile::of(path) == Some(TypeScriptFile::PackageScoped)
    {
        return crate::host::real_path::real_path(path)
            .map(std::borrow::Cow::Owned)
            .map_err(|error| error.to_string());
    }
    Ok(std::borrow::Cow::Borrowed(path))
}

pub(super) const SOURCE_KIND_DETECTION_UNAVAILABLE: &str =
    "native guest code required: source-kind detection is unavailable";

/// `source_kind` of a path that is already its real path, as a module the loader resolved.
pub(crate) fn source_kind_of_real(path: &Path) -> Result<quench_runtime::SourceKind, String> {
    match declared_source_kind(path)? {
        Some(kind) => Ok(kind),
        None => {
            if quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY {
                return Err(SOURCE_KIND_DETECTION_UNAVAILABLE.into());
            }
            let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
            Ok(detect_source_kind_for_path(path, &source_text(&bytes)))
        }
    }
}

/// `source_kind_of_real` of a file whose bytes the caller already holds: detecting from
/// them keeps a second copy of a large file (typescript.js, 9 MB) from being read alongside.
pub(crate) fn source_kind_of_real_bytes(
    path: &Path,
    bytes: &[u8],
) -> Result<quench_runtime::SourceKind, String> {
    match declared_source_kind(path)? {
        Some(kind) => Ok(kind),
        None if quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY => {
            Err(SOURCE_KIND_DETECTION_UNAVAILABLE.into())
        }
        None => Ok(detect_source_kind_for_path(path, &source_text(bytes))),
    }
}

pub(super) fn detect_source_kind_for_path(path: &Path, text: &str) -> quench_runtime::SourceKind {
    if TypeScriptFile::of(path) == Some(TypeScriptFile::PackageScoped) {
        let body = script_body(text);
        let Some(has_module_syntax) = quench_runtime::Engine::typescript_has_module_syntax(body)
        else {
            return quench_runtime::SourceKind::Script;
        };
        if has_module_syntax {
            return quench_runtime::SourceKind::Module;
        }
        let wrapper = [WRAPPER_PREFIX, body, WRAPPER_SUFFIX].concat();
        if valid_source(&wrapper, oxc_span::SourceType::cjs().with_typescript(true)) {
            return quench_runtime::SourceKind::Script;
        }
        return quench_runtime::SourceKind::Module;
    }
    detect_source_kind(text)
}

/// The goal a real path's extension or package scope declares; none when Node's syntax
/// detection of its text decides (`detect_source_kind`).
pub(super) fn declared_source_kind(
    path: &Path,
) -> Result<Option<quench_runtime::SourceKind>, String> {
    match path.extension().and_then(|extension| extension.to_str()) {
        // Node's `wasm` format is an ES module (`esm_wasm`).
        Some("mjs" | "mts" | "wasm") => return Ok(Some(quench_runtime::SourceKind::Module)),
        Some("cjs" | "cts" | "json" | "node") => {
            return Ok(Some(quench_runtime::SourceKind::Script));
        }
        // Node ignores the package type for an unknown extension: its text's syntax decides.
        Some(extension) if extension != "js" && extension != "ts" => return Ok(None),
        _ => {}
    }
    // Package scope is a filesystem/JSON question, not another resolution of
    // this already-resolved file. In particular, do not build a resolver cache
    // (with parsed exports maps) for every source-kind query.
    for package in package_scope_candidates(path) {
        let Some(explicit) = package_type(package)? else {
            continue;
        };
        return Ok(explicit);
    }
    Ok(None)
}

/// The `package.json` files that may decide `path`'s package scope, nearest first: the
/// first that exists does, and no scope crosses a `node_modules` directory.
pub(super) fn package_scope_candidates(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    path.ancestors()
        .skip(1)
        .take_while(|directory| {
            directory
                .file_name()
                .is_none_or(|name| name != "node_modules")
        })
        .map(|directory| directory.join("package.json"))
}

/// The package files whose creation, edit or removal can change `path`'s package scope:
/// each candidate up to and including the one that decides it.
pub(crate) fn package_scope_files(path: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for package in package_scope_candidates(path) {
        let decides = package.is_file();
        files.push(package);
        if decides {
            break;
        }
    }
    files
}

/// Node first accepts the CommonJS wrapper. Only syntax that cannot live in
/// that wrapper triggers ESM detection, including top-level await and lexical
/// declarations of wrapper parameters. OXC owns both grammar and early errors.
/// What a package scope's `package.json` declares: none when the file does not exist,
/// else its `"type"` (none for any other string or none given), or why it is invalid.
pub(super) type PackageType = Result<Option<Option<quench_runtime::SourceKind>>, String>;

thread_local! {
    /// Each `package.json` is read once per thread, as Node's package config reader caches
    /// each file it reads; a package with many modules (date-fns: 316 imports under one
    /// 199 KB `package.json`) otherwise parsed it again for every module. Keyed by the
    /// path's text: `Path`'s own hash walks its components.
    static PACKAGE_TYPES: std::cell::RefCell<rustc_hash::FxHashMap<std::ffi::OsString, PackageType>> =
        Default::default();
}

/// A `package.json`'s `"type"` value, the last one given as `JSON.parse` keeps it; every other
/// key is skipped unbuilt (no map of the whole manifest).
pub(super) struct PackageTypeField(Option<serde_json::Value>);

impl<'de> serde::Deserialize<'de> for PackageTypeField {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(PackageTypeVisitor)
    }
}

/// Reads a `package.json` object for its `"type"` member, as `PackageTypeField` does.
struct PackageTypeVisitor;

impl<'de> serde::de::Visitor<'de> for PackageTypeVisitor {
    type Value = PackageTypeField;
    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a package.json object")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<PackageTypeField, A::Error> {
        let mut declared = None;
        while let Some(key) = map.next_key::<std::borrow::Cow<'de, str>>()? {
            match key.as_ref() {
                "type" => declared = Some(map.next_value::<serde_json::Value>()?),
                _ => {
                    map.next_value::<serde::de::IgnoredAny>()?;
                }
            }
        }
        Ok(PackageTypeField(declared))
    }
    // Any other JSON value declares no type, as `.get("type")` of it finds none.
    fn visit_seq<A: serde::de::SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<PackageTypeField, A::Error> {
        while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
        Ok(PackageTypeField(None))
    }
    fn visit_str<E>(self, _: &str) -> Result<PackageTypeField, E> {
        Ok(PackageTypeField(None))
    }
    fn visit_bool<E>(self, _: bool) -> Result<PackageTypeField, E> {
        Ok(PackageTypeField(None))
    }
    fn visit_i64<E>(self, _: i64) -> Result<PackageTypeField, E> {
        Ok(PackageTypeField(None))
    }
    fn visit_u64<E>(self, _: u64) -> Result<PackageTypeField, E> {
        Ok(PackageTypeField(None))
    }
    fn visit_f64<E>(self, _: f64) -> Result<PackageTypeField, E> {
        Ok(PackageTypeField(None))
    }
    fn visit_unit<E>(self) -> Result<PackageTypeField, E> {
        Ok(PackageTypeField(None))
    }
}

pub(super) fn package_type(package: std::path::PathBuf) -> PackageType {
    if let Some(known) =
        PACKAGE_TYPES.with(|types| types.borrow().get(package.as_os_str()).cloned())
    {
        return known;
    }
    let read = || -> PackageType {
        let text = match std::fs::read_to_string(&package) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{}: {error}", package.display())),
        };
        let PackageTypeField(declared) =
            serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(&text))
                .map_err(|_| format!("Invalid package config {}.", package.display()))?;
        match declared.as_ref() {
            Some(serde_json::Value::String(kind)) if kind == "module" => {
                Ok(Some(Some(quench_runtime::SourceKind::Module)))
            }
            Some(serde_json::Value::String(kind)) if kind == "commonjs" => {
                Ok(Some(Some(quench_runtime::SourceKind::Script)))
            }
            Some(serde_json::Value::String(_)) | None => Ok(Some(None)),
            Some(_) => Err(format!(
                "Invalid package config {}. \"type\" key must be a string",
                package.display()
            )),
        }
    };
    let known = read();
    PACKAGE_TYPES.with(|types| {
        types
            .borrow_mut()
            .insert(package.into_os_string(), known.clone())
    });
    known
}

/// A source file's text, replacing invalid UTF-8 as Node's decoder does. Valid text, nearly
/// every file, is checked by the standard library's faster validation and borrowed.
pub(crate) fn source_text(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => std::borrow::Cow::Borrowed(text),
        Err(_) => String::from_utf8_lossy(bytes),
    }
}

pub(super) fn detect_source_kind(text: &str) -> quench_runtime::SourceKind {
    let text = script_body(text);
    // The goal follows from the text alone, which parsing it (twice, for a module) costs a
    // whole compilation of: typescript.js (9 MB) was parsed on every load. It is kept in the
    // compile cache, keyed by the exact text, as a compiled program is.
    let entry = text_facts_cache().entry(DETECTED_KIND_NAME, &[text]);
    if let Some(kind) = entry.as_ref().and_then(detected_kind_in) {
        return kind;
    }
    let kind = detect_text_kind(text);
    if let Some(entry) = entry {
        entry.store(&[detected_kind_byte(kind)]);
    }
    kind
}

/// The parse goal an earlier detection of `text` kept in the compile cache, computing none.
pub(super) fn cached_source_kind(text: &str) -> Option<quench_runtime::SourceKind> {
    text_facts_cache()
        .entry(DETECTED_KIND_NAME, &[script_body(text)])
        .as_ref()
        .and_then(detected_kind_in)
}

pub(super) fn detected_kind_in(
    entry: &crate::host::compile_cache::CacheEntry,
) -> Option<quench_runtime::SourceKind> {
    entry
        .load()
        .and_then(|bytes| detected_kind_of(bytes.as_ref().as_ref()))
}

/// The compile-cache name a detected parse goal is kept under.
pub(super) const DETECTED_KIND_NAME: &str = "\0quench:detected-source-kind";

/// The cache facts derived from a file's text alone are kept in (its detected parse goal,
/// its static CommonJS exports): this build's compile cache, read from the environment as
/// the host's own is, since they are derived where no host is reachable.
pub(in crate::host::shared_vm) fn text_facts_cache(
) -> &'static crate::host::compile_cache::CompileCache {
    static CACHE: std::sync::OnceLock<crate::host::compile_cache::CompileCache> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(crate::host::compile_cache::CompileCache::from_environment)
}

/// Each parse goal's one-byte cache record.
pub(super) const DETECTED_KIND_BYTES: [(quench_runtime::SourceKind, u8); 2] = [
    (quench_runtime::SourceKind::Script, 0),
    (quench_runtime::SourceKind::Module, 1),
];

pub(super) fn detected_kind_byte(kind: quench_runtime::SourceKind) -> u8 {
    DETECTED_KIND_BYTES
        .iter()
        .find(|(known, _)| *known == kind)
        .map(|(_, byte)| *byte)
        .expect("every parse goal has a record")
}

pub(super) fn detected_kind_of(bytes: &[u8]) -> Option<quench_runtime::SourceKind> {
    let [byte] = bytes else { return None };
    DETECTED_KIND_BYTES
        .iter()
        .find(|(_, known)| known == byte)
        .map(|(kind, _)| *kind)
}

/// The words module syntax is spelled with (Node's `containsModuleSyntax`): an import or export
/// declaration, `import.meta`, `import()` or a top-level `await`. A text holding none is no ES
/// module, which a scan decides without the parses detection otherwise costs.
#[cfg(feature = "source")]
const MODULE_SYNTAX_WORDS: [&str; 3] = ["import", "export", "await"];

/// Whether `word` stands in `text` as a word of its own: no ASCII identifier character on either
/// side (`module.exports` holds none). Any other neighbour may be white space (U+00A0 is), so it
/// counts as a boundary.
#[cfg(feature = "source")]
fn holds_word(text: &str, word: &str) -> bool {
    let identifier = |byte: Option<&u8>| {
        byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
    };
    let bytes = text.as_bytes();
    text.match_indices(word).any(|(at, _)| {
        !identifier(at.checked_sub(1).and_then(|before| bytes.get(before)))
            && !identifier(bytes.get(at + word.len()))
    })
}

/// Node's syntax detection of `text`: the CommonJS wrapper first, then ES module syntax.
/// Parses the text up to twice (the wrapper, then `module_syntax_kind`); callers that
/// already hold a failed wrapper compile use `goal_after_wrapper_syntax_error` instead.
pub(super) fn detect_text_kind(text: &str) -> quench_runtime::SourceKind {
    #[cfg(not(feature = "source"))]
    {
        let _ = text;
        return quench_runtime::SourceKind::Script;
    }
    #[cfg(feature = "source")]
    {
        if !MODULE_SYNTAX_WORDS
            .iter()
            .any(|word| holds_word(text, word))
        {
            return quench_runtime::SourceKind::Script;
        }
        let wrapper = [WRAPPER_PREFIX, text, WRAPPER_SUFFIX].concat();
        // The wrapper is only tested, so the bodies the skim decides are not built.
        if quench_runtime::Engine::syntax_valid_skimming(&wrapper, oxc_span::SourceType::cjs()) {
            return quench_runtime::SourceKind::Script;
        }
        module_syntax_kind(text)
    }
}

/// The module-syntax step of Node's detection, once the CommonJS wrapper is ruled out:
/// `text` is an ES module when it parses as one (unambiguous) or is valid as `.mjs`.
#[cfg(feature = "source")]
pub(super) fn module_syntax_kind(text: &str) -> quench_runtime::SourceKind {
    #[cfg(not(feature = "source"))]
    {
        let _ = text;
        return quench_runtime::SourceKind::Script;
    }
    #[cfg(feature = "source")]
    {
        let allocator = oxc_allocator::Allocator::default();
        let parsed =
            oxc_parser::Parser::new(&allocator, text, oxc_span::SourceType::unambiguous()).parse();
        if parsed.program.source_type.is_module() || valid_source(text, oxc_span::SourceType::mjs())
        {
            quench_runtime::SourceKind::Module
        } else {
            quench_runtime::SourceKind::Script
        }
    }
}

/// The goal of `path` (text `text`, without the wrapper) after its CommonJS wrapper compile
/// failed with a syntax error. That compile already parsed the wrapper, so the wrapper is not
/// parsed again: only the module-syntax step decides. A `.ts` file's own module syntax decides
/// it instead (`typescript_has_module_syntax`): none known is a Script, anything else a Module,
/// since the wrapper just failed to compile.
/// Single parse order for a rejected wrapper: compile (`execute_module`) -> this step.
#[cfg(feature = "source")]
pub(super) fn goal_after_wrapper_syntax_error(
    path: &Path,
    text: &str,
) -> quench_runtime::SourceKind {
    #[cfg(not(feature = "source"))]
    {
        let _ = (path, text);
        return quench_runtime::SourceKind::Script;
    }
    #[cfg(feature = "source")]
    {
        if path.extension().is_some_and(|extension| extension == "ts") {
            return match quench_runtime::Engine::typescript_has_module_syntax(text) {
                None => quench_runtime::SourceKind::Script,
                Some(_) => quench_runtime::SourceKind::Module,
            };
        }
        let kind = module_syntax_kind(text);
        if let Some(entry) = text_facts_cache().entry(DETECTED_KIND_NAME, &[text]) {
            entry.store(&[detected_kind_byte(kind)]);
        }
        kind
    }
}

/// The goal a failed CommonJS wrapper compile (`error`) leaves for `path` with body `text`:
/// a syntax failure decides by module syntax alone (`goal_after_wrapper_syntax_error`); an
/// unsupported compile keeps its error, so it is no ES module; a failure that is not a compile
/// diagnostic (a stack exhaustion, a host failure) decides by full detection, as before.
pub(super) fn failed_wrapper_goal(
    error: &RootedError,
    path: &Path,
    text: &str,
) -> quench_runtime::SourceKind {
    // A wrapper fails to compile only where the source frontend links (`enable_dynamic_source`).
    super::super::source_route(|routes| routes.failed_wrapper_goal)
        .map_or(quench_runtime::SourceKind::Script, |goal| {
            goal(error, path, text)
        })
}

pub(in crate::host::shared_vm) fn failed_wrapper_goal_parsed(
    error: &RootedError,
    path: &Path,
    text: &str,
) -> quench_runtime::SourceKind {
    // Without the front end no wrapper compile happens, and no text parses: a strict image
    // loads only the programs and module sources its build embedded.
    #[cfg(not(feature = "source"))]
    {
        let _ = (error, path, text);
        return quench_runtime::SourceKind::Script;
    }
    #[cfg(feature = "source")]
    match error.compile_failure() {
        Some(quench_runtime::CompileFailureKind::Syntax) => {
            goal_after_wrapper_syntax_error(path, text)
        }
        Some(quench_runtime::CompileFailureKind::Unsupported) => quench_runtime::SourceKind::Script,
        None => detect_source_kind_for_path(path, text),
    }
}

/// Holds one function's tree at a time: the whole tree of a large file (typescript.js, 9 MB)
/// with its semantic tables was the peak of loading it.
pub(super) fn valid_source(source: &str, source_type: oxc_span::SourceType) -> bool {
    // Without the front end no text parses: a strict image loads only embedded programs.
    #[cfg(not(feature = "source"))]
    {
        let _ = (source, source_type);
        return false;
    }
    #[cfg(feature = "source")]
    quench_runtime::Engine::syntax_valid(source, source_type)
}
/// A CommonJS module's executed text without its initial hashbang comment. Keep
/// terminators and BOM whitespace: a BOM before `#!` is not a hashbang in Node.
pub(crate) fn script_body(text: &str) -> &str {
    if text.starts_with("#!") {
        text.find(oxc_syntax::line_terminator::is_line_terminator)
            .map_or("", |end| &text[end..])
    } else {
        text
    }
}

#[cfg(all(test, feature = "source"))]
mod tests;
