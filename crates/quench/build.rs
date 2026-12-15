//! Links the Linux executable at a fixed address: a position-independent executable relocates
//! its pointer tables (`.data.rel.ro`) at every start, dirtying about 1.3 MiB and reading 1 MiB
//! of relocation records, which shows in every process's resident set.
//!
//! On x86-64 Linux the functions the layout corpus executes are laid out first, by how many
//! corpus programs execute them and then by exactly which, each program profiled with an
//! empty and with a warm compile cache (`link/x86_64-linux.order`, written by
//! `tools/link-order.sh` through `quench-symbols`' `symbol-order --sets`, never from a
//! scored bench). A run touches whole pages, so executed code scattered among cold code keeps
//! the cold neighbours' pages resident. Symbols the order names but a build lacks are ignored, so code changes
//! erode the layout silently: retrain the order when start-up RSS rises. Symbol names
//! carry crate hashes, which change with the exact compiler release: `rust-toolchain.toml`
//! names one, and an order is trained with it.

use std::{
    env,
    path::{Path, PathBuf},
};

#[path = "../build_mode.rs"]
mod build_mode;
#[path = "../dep_info.rs"]
mod dep_info;
#[path = "../link_layout.rs"]
mod link_layout;
#[path = "build/unwind_tables.rs"]
mod unwind_tables;

/// The Node-API functions `process.dlopen`ed addons import from the executable.
const NODE_API_DYNAMIC_LIST: &str = "link/node-api.dynamic-list";

/// The fields of OpenSSL 3's `OPENSSL_VERSION_NUMBER` (0xMNN00PP0).
const OPENSSL_MAJOR_SHIFT: u32 = 28;
const OPENSSL_MINOR_SHIFT: u32 = 20;
const OPENSSL_PATCH_SHIFT: u32 = 4;
const OPENSSL_FIELD_MASK: u64 = 0xff;
/// The radix of `DEP_OPENSSL_VERSION_NUMBER`, which the `openssl` build script writes in hexadecimal.
const OPENSSL_VERSION_RADIX: u32 = 16;
/// The first OpenSSL version number with the provider interface (OpenSSL 3.0.0).
const OPENSSL_PROVIDER_VERSION_NUMBER: u64 = 0x3000_0000;

/// Set to `off` to link without the trained symbol order: a build whose code layout owes
/// nothing to a recorded profile (no PGO, BOLT or ordering), for measurements of source
/// changes alone.
const LINK_ORDER_ENV: &str = "QUENCH_LINK_ORDER";
const LINK_ORDER_OFF: &str = "off";

fn main() {
    configure_openssl_version();
    configure_icu();
    // qcheck selects the freestanding crate directly. Its sources then
    // invalidate only that check, and the host needs no LLVM object.
    if build_mode::BuildMode::configure() != build_mode::BuildMode::Check {
        build_replay_support();
    }
    discover_strict_link();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../link_layout.rs");
    println!("cargo:rerun-if-env-changed={LINK_ORDER_ENV}");
    configure_openssl_engine();
    link_binaries_for_target();
}

/// The linked OpenSSL's provider interface and its version, as `process.versions.openssl`.
fn configure_openssl_version() {
    println!("cargo:rustc-check-cfg=cfg(quench_openssl_provider)");
    println!("cargo:rerun-if-env-changed=DEP_OPENSSL_VERSION_NUMBER");
    let version_number = std::env::var("DEP_OPENSSL_VERSION_NUMBER")
        .ok()
        .and_then(|v| u64::from_str_radix(&v, OPENSSL_VERSION_RADIX).ok());
    let provider = version_number.is_some_and(|v| v >= OPENSSL_PROVIDER_VERSION_NUMBER);
    if provider {
        println!("cargo:rustc-cfg=quench_openssl_provider");
    }
    // `process.versions.openssl`: the linked library's MAJOR.MINOR.PATCH, from its
    // OPENSSL_VERSION_NUMBER (0xMNN00PP0 since OpenSSL 3).
    let version = version_number.map_or_else(String::new, |number| {
        format!(
            "{}.{}.{}",
            number >> OPENSSL_MAJOR_SHIFT,
            (number >> OPENSSL_MINOR_SHIFT) & OPENSSL_FIELD_MASK,
            (number >> OPENSSL_PATCH_SHIFT) & OPENSSL_FIELD_MASK
        )
    });
    println!("cargo:rustc-env=QUENCH_OPENSSL_VERSION={version}");
}

/// Whether the linked OpenSSL has an engine interface (`quench_openssl_engine`).
fn configure_openssl_engine() {
    println!("cargo:rustc-check-cfg=cfg(quench_openssl_engine)");
    println!("cargo:rerun-if-env-changed=DEP_OPENSSL_CONF");
    let configuration = std::env::var("DEP_OPENSSL_CONF").unwrap_or_default();
    let alternative = std::env::var_os("DEP_OPENSSL_BORINGSSL").is_some()
        || std::env::var_os("DEP_OPENSSL_AWSLC").is_some();
    if !alternative
        && !configuration
            .split(',')
            .any(|option| option == "OPENSSL_NO_ENGINE")
    {
        println!("cargo:rustc-cfg=quench_openssl_engine");
    }
}

/// Files read only by the CLI linker. Anonymous constants give rustc the
/// binary's dependencies without embedding their bytes or rebuilding the host.
#[derive(Default)]
struct BinaryInputs(String);

impl BinaryInputs {
    fn track(&mut self, name: &str) -> PathBuf {
        use std::fmt::Write;
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        writeln!(self.0, "const _: &[u8] = include_bytes!({path:?});").unwrap();
        path
    }

    fn emit(self) {
        let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
        std::fs::write(out.join("cli_link_inputs.rs"), self.0).expect("write CLI link inputs");
    }
}

/// The link arguments of the binaries for the target, then the link order's export.
fn link_binaries_for_target() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let static_runtime = link_layout::static_runtime();
    let mut inputs = BinaryInputs::default();
    if os == "linux" {
        link_linux_binaries(static_runtime, &mut inputs);
    }
    let layout = link_layout::link_binaries(
        env::var_os(LINK_ORDER_ENV).is_none_or(|value| value != LINK_ORDER_OFF),
    );
    if let Some(driver) = layout.driver() {
        inputs.track(driver);
        align_code_to_huge_pages();
        // Training (tools/link-data.sh) orders only the dynamic CLI's
        // constants. Native images have their own layout and link arguments.
        if !static_runtime && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            let data = inputs.track("link/x86_64-linux.ld");
            println!("cargo::rerun-if-changed={}", data.display());
            println!("cargo::rustc-link-arg-bin=quench=-Wl,-T,{}", data.display());
        }
    }
    inputs.emit();
    export_link_arguments(layout);
}

/// The Linux link arguments: the dynamic list and the unwinder of a dynamic runtime, the
/// deferred crypto probe, and the relocations of a static one.
fn link_linux_binaries(static_runtime: bool, inputs: &mut BinaryInputs) {
    if !static_runtime {
        let list = inputs.track(NODE_API_DYNAMIC_LIST);
        println!(
            "cargo:rustc-link-arg-bins=-Wl,--dynamic-list={}",
            list.display()
        );
        if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            link_static_unwinder();
        }
    }
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        defer_crypto_capabilities();
    }
    if static_runtime {
        // The link's relocations stay in the file (never loaded), so `llvm-bolt` can move
        // basic blocks: the qualification build's block layout (`bolt-profile`).
        println!("cargo:rustc-link-arg-bins=-Wl,--emit-relocs");
    }
}

/// The x86_64 huge page, 2 MiB (`host::start_text::HUGE_PAGE_BYTES`).
const HUGE_PAGE_OPTION: &str = "-Wl,-z,max-page-size=0x200000";

/// Starts each of the CLI's segments on a huge page boundary, in the file as in memory, so the
/// trained order's start block, first in the code segment, lies in one huge page
/// (`host::start_text`). The file grows by the padding, which no run reads (P0, 2026-11-29:
/// 104 -> 108 MB); compiled images keep the default layout.
fn align_code_to_huge_pages() {
    println!("cargo:rustc-link-arg-bin=quench={HUGE_PAGE_OPTION}");
    println!("cargo:rustc-link-arg-bin=quench=-Wl,-z,separate-loadable-segments");
}

/// The C compiler's static unwinder, which `-static-libgcc` links.
const STATIC_UNWINDER: &str = "libgcc_eh.a";

/// Links the unwinder from the C compiler's archive (`STATIC_UNWINDER`) ahead of the shared
/// `libgcc_s` the standard library names, so the loader neither maps nor relocates it at every
/// start (P0, x86_64, 2026-11-29: 0.1 ms and 100 KB resident of a 3.1 ms start). The linker
/// takes each symbol from the first definition it meets, this archive, and drops the shared
/// library as unneeded. Without the archive the link keeps `libgcc_s`.
fn link_static_unwinder() {
    let Ok(output) = std::process::Command::new("cc")
        .arg(format!("-print-file-name={STATIC_UNWINDER}"))
        .output()
    else {
        return;
    };
    let path = std::path::PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let Some(directory) = path
        .parent()
        .filter(|_| path.is_absolute() && path.is_file())
    else {
        return;
    };
    println!("cargo:rustc-link-search=native={}", directory.display());
    println!("cargo:rustc-link-lib=static:+verbatim={STATIC_UNWINDER}");
}

/// The CLI's own capability probe of the static OpenSSL (`src/bin/quench.rs`, `crypto_capabilities`)
/// stands in for the one its archive runs from `.init`, before `main`: every link reference to the
/// probe goes to the CLI's wrapper, which runs it once crypto first initializes.
fn defer_crypto_capabilities() {
    println!("cargo:rustc-link-arg-bin=quench=-Wl,--wrap=OPENSSL_cpuid_setup");
}

/// The functions a compiled image's start executes (`tools/image-link-order.sh`): the bootstrap
/// restore and the native entry, which the CLI's corpus never runs.
const IMAGE_ORDER: &str = "link/x86_64-linux-image.order";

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
            std::fs::write(&*order, combined).expect("write the image link order");
        }
    }
    let arguments: Vec<_> = layout.arguments().collect();
    std::fs::write(
        out.join("executable_link_args.rs"),
        format!("&{arguments:?}"),
    )
    .expect("write executable link arguments");
}

/// Legacy TextDecoder mappings follow ICU, as Node does. Hosts without ICU
/// retain the portable Unicode and single-byte decoders.
fn configure_icu() {
    println!("cargo:rustc-check-cfg=cfg(quench_icu)");
    let Ok(library) = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe("icu-uc")
    else {
        return;
    };
    let Some(major) = library
        .version
        .split('.')
        .next()
        .filter(|major| !major.is_empty() && major.bytes().all(|byte| byte.is_ascii_digit()))
    else {
        return;
    };
    println!("cargo:rustc-cfg=quench_icu");
    println!("cargo:rustc-env=QUENCH_ICU_MAJOR={major}");
    println!("cargo:rustc-env=QUENCH_ICU_VERSION={}", library.version);
    for directory in library.link_paths {
        println!("cargo:rustc-link-search=native={}", directory.display());
    }
    for name in library.libs {
        println!("cargo:rustc-link-lib={name}");
    }
}

/// The source an image links beside its emitted code (`src/aot/replay_support.rs`).
const REPLAY_SUPPORT: &str = "src/aot/replay_support.rs";

/// Compiles the images' support for this build's target to `OUT_DIR/quench_replay.o`,
/// which `quench compile` carries (`aot::image_link`): an object of `core` and C library calls
/// alone, so an image links it with the C library and nothing else, in the time a link takes.
fn build_replay_support() {
    let out = PathBuf::from(env::var("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let manifest =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR"));
    let status = compile_replay_support(&manifest, &out);
    assert!(
        status.success(),
        "the strict image support failed to compile"
    );
    let deps = std::fs::read_to_string(out.join("quench_replay.d"))
        .expect("read rustc dependencies for the image support");
    let sources = dep_info::sources(&manifest, &out, &deps)
        .expect("missing image support sources in rustc dependencies");
    for source in sources {
        println!("cargo:rerun-if-changed={}", source.display());
    }
    unwind_tables::drop_unwind_tables(&out.join("quench_replay.o"));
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
/// adds the strip flag unless `QUENCH_KEEP_SYMBOLS` keeps the symbol table,
/// and at a fixed address, which leaves the loader nothing to relocate (peak RSS 1384 -> 1256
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
    std::fs::write(out.join("strict_link.rs"), source).expect("write the strict image link");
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

/// The program `name` on this machine's path.
fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|directory| directory.join(name))
        .find(|path| path.is_file())
}
