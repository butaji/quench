//! The C library table of a static executable. A static executable has no dynamic symbol table,
//! so the native addons the CLI loads itself (`napi/addon_loader`) cannot bind to the C library
//! through `dlsym`. The build script writes one table instead: each name the shared C library
//! exports that its static archives define, bound by a reference to the archive's definition.
//! The references pull those archive members into the link, so the table's addresses are the
//! static copies the executable runs.

#[path = "build_write.rs"]
mod build_write;

use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The shared objects whose exported names the table draws from: the C library, the math
/// library and the unwinder that addons import as `libc.so.6`, `libm.so.6` and `libgcc_s.so.1`.
const SHARED_OBJECTS: &[&str] = &["libc.so.6", "libm.so.6", "libgcc_s.so.1"];

/// The static archives a static link takes the names from, with whether each must exist.
/// `libpthread.a` is empty from glibc 2.34 on, when its functions moved into `libc.a`; older
/// C libraries keep it as a real archive, so it is taken when present.
const ARCHIVES: &[(&str, bool)] = &[
    ("libc.a", true),
    ("libm.a", true),
    ("libpthread.a", false),
    ("libgcc_eh.a", true),
    ("libgcc.a", true),
];

/// The symbol version of the C library's internal interface, which no addon may bind to.
const PRIVATE_VERSION: &str = "GLIBC_PRIVATE";

/// The symbols the executable's own loader serves, so a table entry would shadow them: an addon's
/// `dlopen` and `dl_iterate_phdr` calls reach the loader and the unwinder wraps, not the archive.
const LOADER_OWNED: &[&str] = &[
    "dlopen",
    "dlsym",
    "dlvsym",
    "dlclose",
    "dlerror",
    "dladdr",
    "dladdr1",
    "dlinfo",
    "dl_iterate_phdr",
    "_dl_find_object",
    "__tls_get_addr",
];

/// The `nm` symbol types of a global definition in an archive: text, weak, data, bss, read-only,
/// weak data, and GNU indirect functions. Local definitions (lower case) are not linkable.
const GLOBAL_KINDS: &str = "TWDBRVi";

/// Writes the table source `OUT_DIR/c_library_table.rs` for the static executable.
pub fn write_table(out: &Path) {
    let names = table_names();
    build_write::write_if_changed(out, render(&names)).expect("write the C library table");
}

/// The sorted names the table holds: the shared objects' public exports that a static archive
/// defines globally, without the loader-owned and unlinkable names.
fn table_names() -> BTreeSet<String> {
    let mut exports = BTreeSet::new();
    for object in SHARED_OBJECTS {
        let path = locate(object, true).expect("a required file is located");
        exports.extend(shared_exports(&path));
    }
    let mut definitions = BTreeSet::new();
    for (archive, required) in ARCHIVES {
        if let Some(path) = locate(archive, *required) {
            for member in archives_of(&path) {
                definitions.extend(archive_definitions(&member));
            }
        }
    }
    exports
        .intersection(&definitions)
        .filter(|name| !LOADER_OWNED.contains(&name.as_str()) && linkable(name))
        .cloned()
        .collect()
}

/// Whether `name` is a plain identifier the assembler and linker take as a symbol name.
fn linkable(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.')
}

/// The path of the file `name` the C compiler's driver resolves, if it exists. A missing
/// required file stops the build: a static executable cannot bind addons without it.
fn locate(name: &str, required: bool) -> Option<PathBuf> {
    let output = Command::new(compiler())
        .arg(format!("-print-file-name={name}"))
        .output()
        .unwrap_or_else(|error| panic!("run the C compiler to locate {name}: {error}"));
    let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    if path.is_absolute() && path.is_file() {
        return Some(path);
    }
    assert!(
        !required,
        "a static executable needs {name} to build its C library table: install the C library's development files"
    );
    None
}

/// The C compiler whose driver the static link uses (`CC`, else `cc`).
fn compiler() -> String {
    std::env::var("CC").unwrap_or_else(|_| "cc".into())
}

/// The archive files a static link takes `path` from: `path` itself, or the archives a linker
/// script names (glibc's `libm.a` is one: it groups `libm-2.*.a` and `libmvec.a`).
fn archives_of(path: &Path) -> Vec<PathBuf> {
    let bytes = fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    if bytes.starts_with(b"!<arch>") {
        return vec![path.to_owned()];
    }
    let directory = path.parent().unwrap_or(Path::new("."));
    String::from_utf8_lossy(&bytes)
        .split(|character: char| character.is_whitespace() || character == '(' || character == ')')
        .filter(|token| token.ends_with(".a"))
        .map(|token| directory.join(token))
        .collect()
}

/// The output of `nm` on `path`, the dynamic symbols of a shared object when `dynamic`.
fn nm_output(path: &Path, dynamic: bool) -> String {
    let tool = std::env::var("NM").unwrap_or_else(|_| "nm".into());
    let mut command = Command::new(&tool);
    if dynamic {
        command.arg("-D");
    }
    let output = command
        .arg("--defined-only")
        .arg(path)
        .output()
        .unwrap_or_else(|error| {
            panic!("run {tool} for the static C library table: {error} (install binutils)")
        });
    assert!(
        output.status.success(),
        "{tool} failed on {}",
        path.display()
    );
    String::from_utf8(output.stdout).expect("nm output is UTF-8")
}

/// The public names a shared object exports, unversioned: its defined dynamic symbols whose
/// version is not the C library's private interface. Version nodes (`nm` type `A`) are not symbols.
fn shared_exports(path: &Path) -> BTreeSet<String> {
    nm_output(path, true)
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let &[_, kind, name] = fields.as_slice() else {
                return None;
            };
            let (base, version) = name.split_once('@').map_or((name, ""), |(base, version)| {
                (base, version.trim_start_matches('@'))
            });
            (kind != "A" && version != PRIVATE_VERSION).then(|| base.to_owned())
        })
        .collect()
}

/// The names an archive or object defines globally, in the kinds `GLOBAL_KINDS`.
fn archive_definitions(path: &Path) -> BTreeSet<String> {
    nm_output(path, false)
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let &[_, kind, name] = fields.as_slice() else {
                return None;
            };
            (kind.len() == 1 && GLOBAL_KINDS.contains(kind)).then(|| name.to_owned())
        })
        .collect()
}

/// The table's source: an `extern` block that references each symbol, then the sorted table of
/// their addresses. The references are what link the archive members in.
fn render(names: &BTreeSet<String>) -> String {
    let mut source = String::from(
        "// Generated by crates/quench/build.rs for the static executable's C library table.\n",
    );
    source.push_str(
        "#[allow(clashing_extern_declarations, non_upper_case_globals)]\nunsafe extern \"C\" {\n",
    );
    for (index, name) in names.iter().enumerate() {
        writeln!(
            source,
            "    #[link_name = {name:?}]\n    static S_{index}: u8;"
        )
        .unwrap();
    }
    source.push_str("}\n\n/// The C library's symbols, sorted by name.\npub static C_LIBRARY: &[quench_node::modules::napi::CSymbol] = &[\n");
    for (index, name) in names.iter().enumerate() {
        writeln!(
            source,
            "    quench_node::modules::napi::CSymbol {{ name: {name:?}, address: &raw const S_{index} as *const () }},"
        )
        .unwrap();
    }
    source.push_str("];\n");
    source
}
