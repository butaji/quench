use super::*;

/// Dumps each saved run of the linked image at `image`, which still has its symbol table
/// (`image_dump`); none where any cannot be dumped, which `report` names.
pub(in crate::aot) fn dump_saved_waits(
    image: &Path,
    saved: &[SavedWait],
    work: &Path,
    report: &mut Value,
) -> Vec<super::super::image_dump::Dump> {
    let dumped = (|| -> Result<(Vec<super::super::image_dump::Dump>, Value), String> {
        let mut raws = Vec::new();
        for (index, wait) in saved.iter().enumerate() {
            // Twice: a word that differs between the runs is an address of the run's own
            // (`image_dump::finish`).
            let raw = dump_run(image, index, wait, &work.join(format!("dump-{index}.raw")))?;
            let again = dump_run(
                image,
                index,
                wait,
                &work.join(format!("dump-{index}.again")),
            )?;
            raws.push((raw, again));
        }
        let dumps = finish_dumps(image, &raws)?;
        let summary = raws.iter().zip(&dumps)
            .map(|((raw, _), dump)| json!({"raw_bytes": raw.len(), "page_bytes": dump.runs.iter().map(|run| run.1.len()).sum::<usize>()}))
            .collect::<Vec<_>>();
        Ok((dumps, json!(summary)))
    })();
    match dumped {
        Ok((dumps, summary)) => {
            report["dump"] = json!({"status": "prepared", "runs": summary});
            dumps
        }
        Err(error) => {
            report["dump"] = json!({"status": "unavailable", "diagnostic": error});
            Vec::new()
        }
    }
}

/// Runs the image with `wait`'s answers and the dump variable naming the saved run `index` and
/// `raw_path`, and reads the raw dump the run writes to `raw_path`.
pub(super) fn dump_run(
    image: &Path,
    index: usize,
    wait: &SavedWait,
    raw_path: &Path,
) -> Result<Vec<u8>, String> {
    let mut run = Command::new(image);
    crate::host::startup_snapshot::neutralize_native_bootstrap_environment(&mut run);
    for name in ["QUENCH_DEV", "QUENCH_TRACE", "NODE_OPTIONS"] {
        run.env_remove(name);
    }
    for (question, answer) in &wait.answers {
        match (question, answer) {
            (super::super::prefix::Question::Environment(name, value), true) => {
                run.env(name, value);
            }
            // `FORCE_COLOR` decides `shouldColorize` alone.
            (super::super::prefix::Question::Colorize(_), colorize) => {
                run.env("FORCE_COLOR", if *colorize { "1" } else { "0" });
            }
            _ => {}
        }
    }
    run.env(
        super::super::image_dump::DUMP_VARIABLE,
        format!("{index}:{}", raw_path.display()),
    )
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null());
    quench_runtime::native_link::checked_output(&mut run, "image dump")?;
    fs::read(raw_path).map_err(|error| error.to_string())
}

/// Each pair of dumping runs' raw dumps (`image_dump::write`) of the executable at `image`,
/// which still has its symbol table, finished (`image_dump::finish`): of its statics and
/// thread-locals only the runtime's own (`UNDUMPED`) that the run changed are kept.
/// The file offset and file size of the thread-local segment, and its block's size below the
/// thread pointer (its memory size rounded to its alignment).
fn thread_local_segment(bytes: &[u8]) -> Result<(u64, u64, u64), String> {
    use object::read::elf::ProgramHeader;
    let elf = object::read::elf::ElfFile64::<object::Endianness>::parse(bytes)
        .map_err(|error| error.to_string())?;
    let endian = elf.endian();
    let header = elf
        .elf_program_headers()
        .iter()
        .find(|header| header.p_type(endian) == object::elf::PT_TLS)
        .ok_or("the image has no thread-local segment")?;
    let align = header.p_align(endian).max(1);
    let block = header.p_memsz(endian).next_multiple_of(align);
    Ok((header.p_offset(endian), header.p_filesz(endian), block))
}

pub(crate) fn finish_dumps(
    image: &Path,
    raws: &[(Vec<u8>, Vec<u8>)],
) -> Result<Vec<super::super::image_dump::Dump>, String> {
    let bytes = fs::read(image).map_err(|error| error.to_string())?;
    let file = object::File::parse(&*bytes).map_err(|error| error.to_string())?;
    // The thread-local segment: its initial image and its block's size below the thread pointer.
    let (tls_offset, tls_file, block) = thread_local_segment(&bytes)?;
    let (keep_statics, keep_tls) = kept_ranges(&file, block);
    let initial = |address: u64, length: usize| initial_bytes(&file, address, length);
    let tls_initial = |below: u64, length: usize| {
        tls_initial_bytes(&bytes, (tls_offset, tls_file), block, below, length)
    };
    raws.iter()
        .map(|(raw, again)| {
            super::super::image_dump::finish(
                raw,
                again,
                &keep_statics,
                &keep_tls,
                &initial,
                &tls_initial,
            )
        })
        .collect()
}

/// The address ranges of the image's writable statics a dump keeps, and of its thread-local block
/// that it keeps, as distances below the block's end (`block`).
pub(super) fn kept_ranges(file: &object::File, block: u64) -> (Vec<(u64, u64)>, Vec<(u64, u64)>) {
    use object::{Object, ObjectSection, ObjectSymbol};
    let mut keep_statics = Vec::new();
    let mut keep_tls = Vec::new();
    for symbol in file.symbols() {
        if symbol.size() == 0 || !symbol.name().is_ok_and(dumped_symbol) {
            continue;
        }
        match symbol.kind() {
            object::SymbolKind::Tls => keep_tls.push((
                block - symbol.address(),
                block - symbol.address() - symbol.size(),
            )),
            object::SymbolKind::Data => {
                let writable = symbol.section_index().and_then(|index| file.section_by_index(index).ok()).is_some_and(|section| {
                    matches!(section.flags(), object::SectionFlags::Elf { sh_flags } if sh_flags & u64::from(object::elf::SHF_WRITE) != 0)
                });
                if writable {
                    keep_statics.push((symbol.address(), symbol.address() + symbol.size()));
                }
            }
            _ => {}
        }
    }
    (keep_statics, keep_tls)
}

/// The bytes at `address` of `length`, in the image's file view: its sections' data, zero where
/// no section holds them.
pub(super) fn initial_bytes(file: &object::File, address: u64, length: usize) -> Vec<u8> {
    use object::{Object, ObjectSection};
    let mut out = vec![0u8; length];
    for section in file.sections() {
        let (start, size) = (section.address(), section.size());
        if address >= start && address + length as u64 <= start + size {
            if let Ok(data) = section.data() {
                if let Some(slice) =
                    data.get((address - start) as usize..(address - start) as usize + length)
                {
                    out.copy_from_slice(slice);
                }
            }
        }
    }
    out
}

/// The image's inputs with its startup snapshot (`--bootstrap-worker`), or without one when the
/// snapshot cannot be prepared; the catalog gains the start's constants either way.
/// Also the host operations the snapshot's heap holds (`build_bootstrap`).
pub(super) fn bootstrap_inputs(
    graph: &DependencyGraph,
    work: &Path,
    native_entry: &Path,
    inputs: NativeImageInputs,
    report: &mut Value,
) -> Result<
    (
        NativeImageInputs,
        Option<super::super::prefix::HeldOperations>,
    ),
    String,
> {
    let bootstrap = work.join("bootstrap.bin");
    let mut worker =
        Command::new(crate::shared_run::current_executable().map_err(|error| error.to_string())?);
    worker
        .args(["compile", BOOTSTRAP_WORKER_OPTION])
        .arg(native_entry)
        .arg(&bootstrap)
        .args(graph.snapshot_builtins());
    crate::host::startup_snapshot::neutralize_native_bootstrap_environment(&mut worker);
    match quench_runtime::native_link::checked_output(&mut worker, "native bootstrap preparation") {
        Ok(_) => record_bootstrap(graph, bootstrap, inputs, report),
        Err(error) => {
            report["bootstrap"] = json!({"status": "unavailable", "diagnostic": error});
            Ok((inputs, None))
        }
    }
}

/// Records a prepared bootstrap: the catalog's ABI assertion, the report, and the held operations of
/// the snapshot's heap, with the bootstrap file as the inputs' own.
pub(super) fn record_bootstrap(
    graph: &DependencyGraph,
    bootstrap: PathBuf,
    inputs: NativeImageInputs,
    report: &mut Value,
) -> Result<
    (
        NativeImageInputs,
        Option<super::super::prefix::HeldOperations>,
    ),
    String,
> {
    let mut catalog = fs::OpenOptions::new()
        .append(true)
        .open(inputs.catalog())
        .map_err(|error| error.to_string())?;
    writeln!(catalog, "const _: () = assert!(quench::aot::BOOTSTRAP_ABI == {:#x}, \"native bootstrap host ABI mismatch\");", super::super::BOOTSTRAP_ABI)
        .map_err(|error| error.to_string())?;
    report["bootstrap"] = json!({"status": "prepared", "builtins": graph.snapshot_builtins(), "bytes": fs::metadata(&bootstrap).map_err(|error| error.to_string())?.len(),
        "configuration": "neutral", "namespace": "native entry atom IDs preserved", "host_abi": format!("{:#x}", super::super::BOOTSTRAP_ABI),
        // The code the startup heap's programs carry, which runs on the interpreter.
        "heap_code": fs::read(bootstrap.with_extension("code")).ok().and_then(|code| serde_json::from_slice::<Value>(&code).ok())});
    let held = serde_json::from_slice(
        &fs::read(bootstrap.with_extension("operations")).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    Ok((inputs.with_bootstrap(bootstrap), Some(held)))
}
