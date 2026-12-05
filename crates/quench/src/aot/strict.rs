//! Strict images: the entry evaluated at build time (`prefix`), and an executable that keeps
//! only what the evaluation left. A program that reads no dynamic input leaves its effects
//! alone, which an image of a few kilobytes replays with no engine linked.
use super::prefix::Residual;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

/// The compile worker option that evaluates an entry at build time.
pub(super) const EVALUATION_WORKER_OPTION: &str = "--evaluation-worker";

/// The compile worker option that resumes an entry from the wait a build-time evaluation saved.
pub(super) const RESUMPTION_WORKER_OPTION: &str = "--resumption-worker";

/// The worker: resumes `entry` from `rest`, the runtime its build-time evaluation saved at its
/// first wait for input (`Residual::Waiting`), with `arguments` as the process's own, and exits
/// with the run's status. It checks a saved wait against the entry run from its start, before
/// an image keeps one.
pub(super) fn resume(entry: &Path, rest: &Path, arguments: Vec<String>) -> Result<(), String> {
    let rest = fs::read(rest).map_err(|error| format!("{}: {error}", rest.display()))?;
    let input = crate::shared_run::SharedInput::File {
        path: entry.to_owned(),
        exec_argv: Vec::new(),
        goal: crate::shared_run::EntryGoal::Node,
    };
    let mut argv = vec!["quench".to_owned(), entry.to_string_lossy().into_owned()];
    argv.extend(arguments);
    match crate::shared_run::resume_shared(input, argv, rest)? {
        crate::shared_run::SharedCompletion::GuestExit { code } => std::process::exit(code),
        _ => Ok(()),
    }
}

/// The worker: evaluates `entry` at build time under `assumptions` (`QUESTION=0|1`, a
/// question by its key and its answer) and writes what it left to `journal`.
pub(super) fn evaluate(entry: &Path, journal: &Path, assumptions: &[String]) -> Result<(), String> {
    super::prefix::begin_spine(parse_assumptions(assumptions)?);
    let (input, argv) = entry_input(entry);
    // Interpreted, so the run's work bound falls at the same point everywhere (`prefix::bound`).
    let completion = crate::shared_run::execute_shared_with_execution_mode(
        input,
        argv,
        quench_runtime::ExecutionMode::Interpreted,
    );
    let dynamic = |input: String| json!({"status": "dynamic", "input": input});
    let report = match (completion, super::prefix::finish()) {
        (_, Residual::Dynamic(input)) => dynamic(input),
        (_, Residual::Question(question)) => {
            return Err(format!(
                "build-time evaluation ended at question {} it answers no to",
                question.key()
            ));
        }
        (_, Residual::Waiting(effects, rest, _, alone)) => waiting(journal, effects, rest, alone)?,
        (Err(error), _) => dynamic(format!("an uncaught error ({error})")),
        (Ok(crate::shared_run::SharedCompletion::PendingTopLevelAwait), _) => {
            dynamic("a top-level await that never settles".into())
        }
        (Ok(completion), Residual::Effects(effects)) => {
            let status = match completion {
                crate::shared_run::SharedCompletion::GuestExit { code } => code,
                _ => 0,
            };
            json!({"status": "effects", "exit": status, "effects": effects})
        }
    };
    write_journal(report, journal)
}

/// The journal report of a run that waits for input: its saved rest is written beside the
/// journal, or, when the state could not be saved, the report names why.
fn waiting(
    journal: &Path,
    effects: Vec<(i32, Vec<u8>)>,
    rest: Result<Vec<u8>, String>,
    alone: bool,
) -> Result<Value, String> {
    match rest {
        Ok(rest) => {
            let path = journal.with_extension("rest");
            fs::write(&path, &rest).map_err(|error| format!("{}: {error}", path.display()))?;
            Ok(
                json!({"status": "waiting", "effects": effects, "rest": path, "rest_bytes": rest.len(), "stdin_alone": alone}),
            )
        }
        Err(why) => Ok(
            json!({"status": "waiting", "effects": effects, "rest": null, "unsaved": why, "stdin_alone": alone}),
        ),
    }
}

/// The shared input and argv that run `entry` as the program, its path the first argument.
fn entry_input(entry: &Path) -> (crate::shared_run::SharedInput, Vec<String>) {
    let input = crate::shared_run::SharedInput::File {
        path: entry.to_owned(),
        exec_argv: Vec::new(),
        goal: crate::shared_run::EntryGoal::Node,
    };
    let argv = vec!["quench".to_owned(), entry.to_string_lossy().into_owned()];
    (input, argv)
}

/// Writes the worker's `report` to `journal`, with the questions it left unasked.
fn write_journal(mut report: Value, journal: &Path) -> Result<(), String> {
    report["unasked"] = json!(
        super::prefix::unasked()
            .iter()
            .map(super::prefix::Question::key)
            .collect::<Vec<_>>()
    );
    fs::write(journal, report.to_string())
        .map_err(|error| format!("{}: {error}", journal.display()))
}

/// The input a run waits for, beside a run that completes under another answer.
const WAITED_INPUT: &str = "standard input, after it waits for it";

/// The answers a worker's `QUESTION=0|1` arguments assume.
pub(super) fn parse_assumptions(assumptions: &[String]) -> Result<Answers, String> {
    assumptions
        .iter()
        .map(|assumption| {
            let (key, value) = assumption
                .rsplit_once('=')
                .ok_or("evaluation assumption must be QUESTION=0|1")?;
            Ok((super::prefix::Question::of_key(key)?, value == "1"))
        })
        .collect()
}

/// The most questions whose answers one image specializes on.
const MOST_QUESTIONS: usize = 3;

/// One specialization of the program: the answers it assumes, its effects in order and its
/// exit status.
struct Variant {
    answers: Answers,
    /// Whether the run reached a wait for input instead of completing.
    waits: bool,
    /// Whether standard input was the sole pending source at that wait (`prefix::reach_wait`).
    alone: bool,
    effects: Vec<(i32, Vec<u8>)>,
    exit: i32,
}

/// What a strict compile made: a strict image; or nothing, because a build-time run waits for
/// input or read a dynamic input, which no strict image keeps code for (`aot::jones` then tries
/// the residual image).
pub(super) enum Outcome {
    Image,
    /// Whether standard input was every waiting run's sole pending source at its wait.
    Waits(bool),
    Dynamic,
}

/// The answers a build-time run assumes, each a question and its answer.
pub(super) type Answers = Vec<(super::prefix::Question, bool)>;

/// Compiles `entry` to a strict image at `output`, in the build directory `work`; `report`
/// gains what the evaluations left.
pub(super) fn compile(
    entry: &Path,
    output: &Path,
    work: &Path,
    report: &mut Value,
) -> Result<Outcome, String> {
    let mut variants = Vec::new();
    if let Some(input) = explore_variants(entry, work, Vec::new(), &mut variants)? {
        report["strict"] = json!({"status": "dynamic_input", "input": input});
        return Ok(Outcome::Dynamic);
    }
    // Runs that wait for input resume in an image with support; one that waits beside one that
    // completes would need both kinds of image.
    if variants.iter().all(|variant| variant.waits) {
        report["strict"] = json!({"status": "waits_for_input", "runs": variants.iter().map(|variant|
            variant.answers.iter().map(|(question, answer)| (question.key(), *answer)).collect::<Vec<_>>()).collect::<Vec<_>>()});
        return Ok(Outcome::Waits(variants.iter().all(|variant| variant.alone)));
    }
    if variants.iter().any(|variant| variant.waits) {
        report["strict"] = json!({"status": "dynamic_input", "input": WAITED_INPUT});
        return Ok(Outcome::Dynamic);
    }
    link(&variants, output, work)?;
    report["strict"] = json!({"status": "image", "evaluation": variants.iter().map(|variant| json!({
        "answers": variant.answers.iter().map(|(question, answer)| (question.key(), *answer)).collect::<Vec<_>>(), "writes": variant.effects.len(),
        "bytes": variant.effects.iter().map(|(_, bytes)| bytes.len()).sum::<usize>(), "exit": variant.exit,
    })).collect::<Vec<_>>()});
    report["engine_linked"] = json!(false);
    Ok(Outcome::Image)
}

/// Evaluates `entry` under `answers`, and once per answer of each question the run asks,
/// adding each run that completes or waits for input to `variants`; or the first dynamic input
/// a run read.
fn explore_variants(
    entry: &Path,
    work: &Path,
    answers: Answers,
    variants: &mut Vec<Variant>,
) -> Result<Option<String>, String> {
    let journal = work.join(format!("evaluation-{}.json", variants.len()));
    let left = run_evaluation(entry, &journal, &answers)?;
    // The run answered no to each question it assumed no answer to: its variant assumes those
    // noes, and each yes, after the noes asked before it, is a run of its own.
    let unasked = left["unasked"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|key| super::prefix::Question::of_key(key.as_str().unwrap_or_default()))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(message) = too_many_questions(&answers, &unasked) {
        return Ok(Some(message));
    }
    let assumed: Answers = answers
        .iter()
        .cloned()
        .chain(unasked.iter().map(|question| (question.clone(), false)))
        .collect();
    if let Some(input) = record_status(&left, &assumed, variants)? {
        return Ok(Some(input));
    }
    for (asked, question) in unasked.iter().enumerate() {
        let mut yes = assumed[..answers.len() + asked].to_vec();
        yes.push((question.clone(), true));
        if let Some(input) = explore_variants(entry, work, yes, variants)? {
            return Ok(Some(input));
        }
    }
    Ok(None)
}

/// The message for a run whose questions, asked and unasked, exceed `MOST_QUESTIONS`.
fn too_many_questions(answers: &Answers, unasked: &[super::prefix::Question]) -> Option<String> {
    (answers.len() + unasked.len() > MOST_QUESTIONS).then(|| {
        format!(
            "more than {MOST_QUESTIONS} yes-or-no inputs ({})",
            unasked
                .last()
                .map(super::prefix::Question::key)
                .unwrap_or_default()
        )
    })
}

/// Runs the build-time evaluation of `entry` under `answers`, and reads back its journal.
fn run_evaluation(entry: &Path, journal: &Path, answers: &Answers) -> Result<Value, String> {
    let mut worker =
        Command::new(crate::shared_run::current_executable().map_err(|error| error.to_string())?);
    worker
        .args(["compile", EVALUATION_WORKER_OPTION])
        .arg(entry)
        .arg(journal)
        .args(
            answers
                .iter()
                .map(|(question, answer)| format!("{}={}", question.key(), u8::from(*answer))),
        );
    crate::host::startup_snapshot::neutralize_native_bootstrap_environment(&mut worker);
    quench_runtime::native_link::checked_output(&mut worker, "build-time evaluation")?;
    serde_json::from_slice(&fs::read(journal).map_err(|error| error.to_string())?)
        .map_err(|error| format!("build-time evaluation journal: {error}"))
}

/// Records the variant the journal's `status` describes under `assumed`, or returns the dynamic
/// input it read.
fn record_status(
    left: &Value,
    assumed: &Answers,
    variants: &mut Vec<Variant>,
) -> Result<Option<String>, String> {
    match left["status"].as_str() {
        Some("effects") => {
            variants.push(effects_variant(left, assumed)?);
            Ok(None)
        }
        Some("waiting") => {
            variants.push(waiting_variant(left, assumed));
            Ok(None)
        }
        Some("dynamic") => Ok(Some(
            left["input"]
                .as_str()
                .unwrap_or("an unnamed input")
                .to_owned(),
        )),
        _ => Err(format!(
            "build-time evaluation journal: unknown status {}",
            left["status"]
        )),
    }
}

/// The variant of an `effects` journal entry: the effects it ran to, and its exit, under `assumed`.
fn effects_variant(left: &Value, assumed: &Answers) -> Result<Variant, String> {
    Ok(Variant {
        answers: assumed.clone(),
        waits: false,
        alone: false,
        effects: serde_json::from_value(left["effects"].clone())
            .map_err(|error| error.to_string())?,
        exit: left["exit"].as_i64().unwrap_or(0) as i32,
    })
}

/// The variant of a `waiting` journal entry: it reads its standard input under `assumed`.
fn waiting_variant(left: &Value, assumed: &Answers) -> Variant {
    Variant {
        answers: assumed.clone(),
        waits: true,
        alone: left["stdin_alone"].as_bool() == Some(true),
        effects: Vec::new(),
        exit: 0,
    }
}

/// Links the image of the program's `variants` at `output`: the entry `replay` emits, the
/// support object this compiler carries and, where it needs one, the C library, stripped of symbols and of
/// sections no call reaches.
fn link(variants: &[Variant], output: &Path, work: &Path) -> Result<(), String> {
    let runs: Vec<super::replay::Run<'_>> = variants
        .iter()
        .map(|variant| super::replay::Run {
            answers: &variant.answers,
            effects: &variant.effects,
            exit: variant.exit,
        })
        .collect();
    let object = super::replay::object(
        &runs,
        &quench_runtime::vm::jit_backend::NativeTarget::default(),
    )?;
    link_object(&object, output, work)
}

/// Links `object`, whose entry is `main`, with the support object this compiler carries at
/// `output`, stripped of symbols unless `QUENCH_KEEP_SYMBOLS` keeps them, and without sections no call reaches.
pub(super) fn link_object(object: &[u8], output: &Path, work: &Path) -> Result<(), String> {
    let (entry, support) = (work.join("strict_image.o"), work.join("replay_support.o"));
    fs::write(&entry, object).map_err(|error| format!("{}: {error}", entry.display()))?;
    fs::write(&support, super::replay::SUPPORT)
        .map_err(|error| format!("{}: {error}", support.display()))?;
    run_linker(&entry, &support, output)?;
    strip_section_headers(output);
    Ok(())
}

/// Links `entry` and `support` at `output`: with the linker `cc` ran at build time, while its
/// files are there, else with `cc` itself.
fn run_linker(entry: &Path, support: &Path, output: &Path) -> Result<(), String> {
    if let Some((linker, arguments)) = STRICT_LINK.linker.filter(|(linker, arguments)| {
        std::iter::once(linker)
            .chain(arguments.iter())
            .all(|word| !word.starts_with('/') || Path::new(word).exists())
    }) {
        let mut link = Command::new(linker);
        for argument in arguments {
            if *argument == STRICT_LINK.output {
                link.arg(output);
            } else if *argument == STRICT_LINK.input {
                link.arg(entry).arg(support);
            } else {
                link.arg(argument);
            }
        }
        link.args(strip_flag());
        if quench_runtime::native_link::checked_output(&mut link, "strict image link").is_ok() {
            return Ok(());
        }
    }
    let mut cc = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()));
    cc.arg("-o")
        .arg(output)
        .arg(entry)
        .arg(support)
        .args(STRICT_LINK.options)
        .args(strip_flag());
    quench_runtime::native_link::checked_output(&mut cc, "strict image link")?;
    Ok(())
}

/// Drops the section table of a stripped bare image: the loader maps it from the program headers
/// alone, and the table with its names is 1 KB of the file (x86_64, 2026-12-02: 27.1 -> 26.1 KB).
/// A kept symbol table keeps its sections, which `nm` and `size` read. The table is dropped in
/// process, without `objcopy`: the header fields are cleared and the file is cut after its loaded
/// content. Only a size step: an image that is not little-endian ELF64, or an I/O error, leaves
/// the linked image as it is.
fn strip_section_headers(output: &Path) {
    if !super::residual::BARE || strip_flag().is_none() {
        return;
    }
    let Ok(mut image) = fs::read(output) else {
        return;
    };
    if drop_section_table(&mut image).is_some() {
        let _kept_whole = fs::write(output, &image);
    }
}

use object::elf::ELFMAG as ELF_MAGIC;
/// ELF identification: after the magic (`ELF_MAGIC`), the class and data encoding bytes.
const EI_CLASS_AT: usize = 4;
const EI_DATA_AT: usize = 5;
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;

/// ELF64 header fields, by byte offset.
const EHDR_PHOFF_AT: usize = 0x20;
const EHDR_SHOFF_AT: usize = 0x28;
const EHDR_EHSIZE_AT: usize = 0x34;
const EHDR_PHENTSIZE_AT: usize = 0x36;
const EHDR_PHNUM_AT: usize = 0x38;
const EHDR_SHENTSIZE_AT: usize = 0x3A;
const EHDR_SHNUM_AT: usize = 0x3C;
const EHDR_SHSTRNDX_AT: usize = 0x3E;

/// ELF64 program header fields, by offset within one entry.
const PHDR_OFFSET_AT: usize = 0x08;
const PHDR_FILESZ_AT: usize = 0x20;

/// Whether `image` is a little-endian ELF64 file.
fn is_elf64_le(image: &[u8]) -> bool {
    image.starts_with(&ELF_MAGIC)
        && image.get(EI_CLASS_AT) == Some(&ELFCLASS64)
        && image.get(EI_DATA_AT) == Some(&ELFDATA2LSB)
}

/// The little-endian `N`-byte field at `at`, or `None` past the end of `bytes`.
fn read_field<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk::<N>().copied()
}

fn read_u64(bytes: &[u8], at: usize) -> Option<u64> {
    read_field(bytes, at).map(u64::from_le_bytes)
}

fn read_u16(bytes: &[u8], at: usize) -> Option<u64> {
    read_field(bytes, at).map(|field| u64::from(u16::from_le_bytes(field)))
}

/// The end of the loaded content of `image`: the ELF header, the program header table and every
/// segment's file bytes, whichever ends last. `None` when `image` is not little-endian ELF64 or
/// its headers do not fit in the file.
fn loaded_end(image: &[u8]) -> Option<u64> {
    if !is_elf64_le(image) {
        return None;
    }
    let phoff = read_u64(image, EHDR_PHOFF_AT)?;
    let phentsize = read_u16(image, EHDR_PHENTSIZE_AT)?;
    let phnum = read_u16(image, EHDR_PHNUM_AT)?;
    let header_end = read_u16(image, EHDR_EHSIZE_AT)?;
    let table_end = phoff.checked_add(phnum.checked_mul(phentsize)?)?;
    (0..phnum).try_fold(table_end.max(header_end), |end, index| {
        let entry = usize::try_from(phoff.checked_add(index.checked_mul(phentsize)?)?).ok()?;
        let segment_end = read_u64(image, entry.checked_add(PHDR_OFFSET_AT)?)?
            .checked_add(read_u64(image, entry.checked_add(PHDR_FILESZ_AT)?)?)?;
        Some(end.max(segment_end))
    })
}

/// Writes the little-endian `value` over the field at `at`, or `None` past the end of `image`.
fn write_field<const N: usize>(image: &mut [u8], at: usize, value: [u8; N]) -> Option<()> {
    *image.get_mut(at..)?.first_chunk_mut::<N>()? = value;
    Some(())
}

/// Clears the section table of the ELF64 little-endian `image` and cuts the file after its loaded
/// content. `None` when that content cannot be found in the file; the caller then writes nothing.
fn drop_section_table(image: &mut Vec<u8>) -> Option<()> {
    let end = usize::try_from(loaded_end(image)?).ok()?;
    if end > image.len() {
        return None;
    }
    write_field(image, EHDR_SHOFF_AT, 0u64.to_le_bytes())?;
    write_field(image, EHDR_SHENTSIZE_AT, 0u16.to_le_bytes())?;
    write_field(image, EHDR_SHNUM_AT, 0u16.to_le_bytes())?;
    write_field(image, EHDR_SHSTRNDX_AT, 0u16.to_le_bytes())?;
    image.truncate(end);
    Some(())
}

/// The linker flag that strips the image's symbol table, unless `QUENCH_KEEP_SYMBOLS` keeps it.
const STRIP_SYMBOLS: &str = "-s";

/// `STRIP_SYMBOLS` where the symbol table is not kept: the strict link is the only place the strip is decided.
fn strip_flag() -> Option<&'static str> {
    (!quench_runtime::vm::switches::keep_symbols()).then_some(STRIP_SYMBOLS)
}

/// How a strict image links, as this compiler's build found it (`build.rs`, `discover_strict_link`).
struct StrictLink {
    /// The `cc` options.
    options: &'static [&'static str],
    /// The placeholders of the output and of the inputs in `linker`'s arguments.
    output: &'static str,
    input: &'static str,
    /// The linker `cc` runs and its arguments, where the build found them.
    linker: Option<(&'static str, &'static [&'static str])>,
}

const STRICT_LINK: StrictLink = include!(concat!(env!("OUT_DIR"), "/strict_link.rs"));
