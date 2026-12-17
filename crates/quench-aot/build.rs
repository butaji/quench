//! Generate the replay object and image linker inputs for the AOT compiler.

use std::{
    env,
    path::{Path, PathBuf},
};

#[path = "../build_mode.rs"]
mod build_mode;
#[path = "../build_write.rs"]
mod build_write;
#[path = "../dep_info.rs"]
mod dep_info;
#[allow(dead_code)]
#[path = "../quench-runtime/src/fnv.rs"]
mod fnv;
#[path = "../link_layout.rs"]
pub mod link_layout;
#[path = "../runtime_order.rs"]
mod runtime_order;
#[path = "../quench/build/unwind_tables.rs"]
mod unwind_tables;
use link_layout::on_path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    build_mode::configure();
    if !build_mode::CHECK {
        build_replay_support();
    }
    discover_strict_link();
    export_link_arguments(runtime_order::layout::<false>());
}

/// The functions a compiled image's start executes (`tools/image-link-order.sh`): the bootstrap
/// restore and the native entry, which the CLI's corpus never runs.
const IMAGE_ORDER: &str = "../quench/link/x86_64-linux-image.order";

/// `quench compile` links native images as this crate's binaries are linked (`aot/link.rs`),
/// with the image start's functions laid ahead of the run order (the linker takes one order).
fn export_link_arguments(mut layout: link_layout::LinkLayout) {
    let out = PathBuf::from(env::var("OUT_DIR").expect("Cargo sets OUT_DIR"));
    if let Some(order) = &mut layout.order {
        println!("cargo::rerun-if-changed={IMAGE_ORDER}");
        if let Ok(start) = std::fs::read_to_string(IMAGE_ORDER) {
            let run = std::fs::read_to_string(&*order).expect("read the run link order");
            let mut seen = std::collections::HashSet::new();
            let mut combined = String::with_capacity(start.len() + run.len());
            for symbol in start.lines().chain(run.lines()) {
                if seen.insert(symbol) {
                    combined.push_str(symbol);
                    combined.push('\n');
                }
            }
            *order = out.join("image.order");
            build_write::write_if_changed(order, &combined).expect("write the image link order");
        }
    }
    let arguments: Vec<_> = layout.arguments().collect();
    build_write::write_if_changed(
        &out.join("executable_link_args.rs"),
        format!("&{arguments:?}"),
    )
    .expect("write executable link arguments");
}

/// The source an image links beside its emitted code (`src/aot/replay_support.rs`).
const REPLAY_SUPPORT: &str = "../quench/src/aot/replay_support.rs";
const REPLAY_OBJECT_FILE: &str = "quench_replay.o";
const REPLAY_DEP_FILE: &str = "quench_replay.d";
const REPLAY_STAMP_FILE: &str = "quench_replay.stamp";

fn replay_sources(manifest: &Path, out: &Path) -> Option<std::collections::BTreeSet<PathBuf>> {
    let deps = std::fs::read_to_string(out.join(REPLAY_DEP_FILE)).ok()?;
    dep_info::sources(manifest, out, &deps)
}

fn emit_replay_reruns(sources: &std::collections::BTreeSet<PathBuf>) {
    for source in sources {
        println!("cargo:rerun-if-changed={}", source.display());
    }
}

fn replay_stamp(sources: &std::collections::BTreeSet<PathBuf>) -> Option<String> {
    let mut hash = fnv::Fnv128::new();
    hash.field(env::var("TARGET").unwrap_or_default().as_bytes());
    hash.field(support_relocation_model().as_bytes());
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let version = std::process::Command::new(rustc)
        .arg("-vV")
        .output()
        .ok()?
        .stdout;
    hash.field(&version);
    for source in sources {
        let bytes = std::fs::read(source).ok()?;
        hash.field(source.as_os_str().as_encoded_bytes());
        hash.field(&bytes);
    }
    Some(format!("{:032x}", hash.0))
}

fn replay_cache_hit(manifest: &Path, out: &Path) -> Option<std::collections::BTreeSet<PathBuf>> {
    if !out.join(REPLAY_OBJECT_FILE).is_file() {
        return None;
    }
    let sources = replay_sources(manifest, out)?;
    let expected = replay_stamp(&sources)?;
    let current = std::fs::read_to_string(out.join(REPLAY_STAMP_FILE)).ok()?;
    (current == expected).then_some(sources)
}

/// Compiles the images' support for this build's target to `OUT_DIR/quench_replay.o`,
/// which `quench compile` carries (`aot::image_link`): an object of `core` and C library calls
/// alone, so an image links it with the C library and nothing else, in the time a link takes.
fn build_replay_support() {
    let out = PathBuf::from(env::var("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let manifest =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR"));
    if let Some(sources) = replay_cache_hit(&manifest, &out) {
        emit_replay_reruns(&sources);
        return;
    }
    let _ = std::fs::remove_file(out.join(REPLAY_STAMP_FILE));
    let status = compile_replay_support(&manifest, &out);
    assert!(
        status.success(),
        "the strict image support failed to compile"
    );
    let sources =
        replay_sources(&manifest, &out).expect("missing image support sources in rustc dependencies");
    emit_replay_reruns(&sources);
    unwind_tables::drop_unwind_tables(&out.join(REPLAY_OBJECT_FILE));
    if let Some(stamp) = replay_stamp(&sources) {
        let _ = build_write::write_if_changed(&out.join(REPLAY_STAMP_FILE), stamp);
    }
}

/// The `rustc` run that compiles the support object to `out/quench_replay.o` for this target.
fn compile_replay_support(manifest: &Path, out: &Path) -> std::process::ExitStatus {
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    std::process::Command::new(rustc)
        .args([
            "--edition",
            "2024",
            "--crate-type",
            "lib",
            "--emit",
            "obj,dep-info",
            "--crate-name",
            "quench_replay",
        ])
        .args([
            "-C",
            "panic=abort",
            // panic=abort never unwinds, so the unwind tables are dead weight in the image.
            "-C",
            "force-unwind-tables=no",
            "-C",
            "opt-level=s",
            "-C",
            "codegen-units=1",
            "-C",
            "debuginfo=0",
        ])
        .args(["-C", support_relocation_model()])
        .arg("--target")
        .arg(env::var("TARGET").expect("Cargo sets TARGET"))
        .arg("--out-dir")
        .arg(out)
        .arg(manifest.join(REPLAY_SUPPORT))
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTFLAGS")
        .status()
        .expect("run rustc for the strict image support")
}

/// Whether the support is the whole run time of an image (`src/aot/replay_support.rs`):
/// the x86_64 and aarch64 Linux targets, which link the image static and C-library free.
fn bare_target() -> bool {
    env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "linux")
        && env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch| arch == "x86_64" || arch == "aarch64")
}

/// The support object's relocation model: a bare image is non-PIE, so its code and data
/// need no GOT or PIC pointer tables (`.got` and `.data.rel.ro` shrink, replay_support,
/// x86_64, 2026-12-02: image 27.5 -> 27.1 KB).
fn support_relocation_model() -> &'static str {
    if bare_target() {
        "relocation-model=static"
    } else {
        "relocation-model=pic"
    }
}

/// The `cc` options of an image link, without the sections no call reaches; `aot::image_link`
/// adds the strip flag, and at a fixed address, which leaves the loader nothing to relocate (peak RSS 1384 -> 1256
/// KB for `console.log(1)`, x86_64, 2026-11-29). Where the support is the whole run time
/// (`bare_target`), the image is static and links no C library: no loader runs
/// (start-up 0.85 -> 0.2 ms, peak RSS 1384 -> 648 KB, against the C twin's dynamic glibc).
/// Its RELRO segment is dropped (no dynamic relocation remains for it to protect), which pads
/// the file to a page boundary where RELRO would pad it past the code, and its build id note
/// is left out: 30.1 -> 27.1 KB with the static support (x86_64, 2026-12-02).
/// Its data follows its code in the file within a cache line rather than at the next page (the
/// common page size gold pads the file to): the data's pages still map apart from the code's, at
/// addresses congruent with their offsets, so only the file's padding goes (splay 35.6 -> 33.7 KB
/// before the section table is dropped, x86_64, 2026-12-05).
/// `aot::image_link` passes the same.
fn strict_link_options() -> &'static [&'static str] {
    if bare_target() {
        &[
            "-Wl,--gc-sections",
            "-no-pie",
            "-static",
            "-nostdlib",
            "-Wl,-z,norelro",
            "-Wl,--build-id=none",
            "-Wl,-z,common-page-size=64",
        ]
    } else {
        &["-Wl,--gc-sections", "-no-pie"]
    }
}

/// The placeholders of the strict image link `discover_strict_link` records.
const LINK_OUTPUT: &str = "QUENCH_LINK_OUTPUT";
const LINK_INPUT: &str = "QUENCH_LINK_INPUT.o";

/// Records the linker command `cc` runs for a strict image (`cc -### -o OUT IN.o
/// -Wl,--gc-sections`), with the LTO plugin left out and `ld.gold` for `collect2` where it
/// is on the path, in `OUT_DIR/strict_link.rs`: an image links in the time its linker
/// takes, without the driver's two processes (16 -> 7 ms, x86_64, 2026-11-29). The C
/// toolchain is a fact of this machine, checked here once; `aot::image_link` falls back to `cc`
/// where a recorded file is gone.
fn discover_strict_link() {
    println!("cargo:rerun-if-env-changed=CC");
    let out = PathBuf::from(env::var("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let cc = env::var_os("CC").unwrap_or_else(|| "cc".into());
    let recorded = std::process::Command::new(cc)
        .args(["-###", "-o", LINK_OUTPUT, LINK_INPUT])
        .args(strict_link_options())
        .output()
        .ok()
        .and_then(|output| {
            let text = String::from_utf8_lossy(&output.stderr).into_owned();
            text.lines()
                .rev()
                .find(|line| line.contains(LINK_INPUT))
                .map(split_command)
        })
        .and_then(recorded_linker);
    let link = match recorded {
        Some((program, arguments)) => format!("Some(({program:?}, &{arguments:?}))"),
        None => "None".to_owned(),
    };
    let source = format!(
        "StrictLink {{ options: &{:?}, output: {LINK_OUTPUT:?}, input: {LINK_INPUT:?}, linker: {link} }}",
        strict_link_options()
    );
    build_write::write_if_changed(&out.join("strict_link.rs"), source)
        .expect("write the strict image link");
}

/// The linker a recorded command runs and the arguments it keeps: `collect2` runs the gold
/// linker where it is on the path, and the LTO plugin's arguments are left out.
fn recorded_linker(words: Vec<String>) -> Option<(String, Vec<String>)> {
    let (program, arguments) = words.split_first()?;
    let program = if Path::new(program)
        .file_name()?
        .to_str()?
        .starts_with("collect2")
    {
        on_path("ld.gold").or_else(|| on_path("ld"))?
    } else {
        PathBuf::from(program)
    };
    let mut kept = Vec::new();
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        if argument == "-plugin" {
            arguments.next();
        } else if !argument.starts_with("-plugin-opt=") {
            kept.push(argument.clone());
        }
    }
    Some((program.to_str()?.to_owned(), kept))
}

/// The words of a command as `cc -###` prints it: separated by spaces, each maybe in double
/// quotes with backslash escapes.
fn split_command(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut chars = line.trim().chars().peekable();
    while chars.peek().is_some() {
        let mut word = String::new();
        let mut quoted = false;
        while let Some(char) = chars.next() {
            match char {
                '"' => quoted = !quoted,
                '\\' if quoted => word.extend(chars.next()),
                ' ' if !quoted => break,
                other => word.push(other),
            }
        }
        if !word.is_empty() {
            words.push(word);
        }
    }
    words
}
