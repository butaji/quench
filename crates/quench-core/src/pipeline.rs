//! The one path every front end takes (QuenchCode, Lua, later JS and Wasm): a program term is
//! moved to words, specialized by the partial evaluator (`pe-program-with` in the DSL), printed
//! to closures and run (spec rule W1). Front ends differ only in how they build the term and
//! read the result; reports come from `QUENCH_TRACE` (`trace`).

use crate::domain::Domain;
use crate::eval;
use crate::heap::Heap;
use crate::kernel::{Fault, Machine};
use crate::read;
use crate::repr::word::Boxed;
use crate::residual::exec::{Exit, Step};
use crate::residual::seed::ProgramCode;
use crate::residual::{self, Program, State};
use crate::term::T;
use crate::trace::{self, Phases};

mod cost_report;
mod direct;
mod library;

pub use library::{boot, image_file as library_image, write_atomically};
pub use report::{OwnerRow, owner_rows};
mod pe_words;
mod report;
mod residual_cache;
mod why;

/// The front end's term for the empty program, lowered into the machine it is given: the library
/// cache specializes it to build the library. `None` runs without the cache.
pub type Warm<'a> = Option<&'a dyn Fn(&mut Machine) -> Result<T, String>>;

/// A program specialized and printed: its heap, its printed code and the residual term.
pub struct Printed {
    pub heap: Heap,
    pub program: Program,
    pub code: T,
}

/// What happens to the owners a machine's runs build (the printed program, the run state, the
/// partial evaluator's state) when they end. A process that exits after its run leaks them: the OS
/// reclaims the memory, and freeing every node is pure cost. Library and test callers drop them.
#[derive(Clone, Copy, Default)]
pub enum Teardown {
    #[default]
    Scoped,
    Process,
}

impl Teardown {
    /// Ends the lifetime of `owner`: dropped, or leaked when the process exits right after.
    pub fn end<T>(self, owner: T) {
        match self {
            Self::Scoped => drop(owner),
            Self::Process => std::mem::forget(owner),
        }
    }
}

/// Runs `term` on words and returns its value as a term. Output is appended to `m.out`.
pub fn run_words(m: &mut Machine, term: T, clock: &Phases, warm: Warm) -> Result<T, String> {
    if trace::dev("direct") {
        return direct::run(m, term, clock);
    }
    let printed = print_program(m, term, clock, warm, report_state())?;
    execute(m, printed, clock)
}

/// Runs a printed program; the value is returned as a term. `code` is the term it was printed from
/// (for the profile's labels).
pub fn execute(m: &mut Machine, Printed { mut heap, program, code }: Printed, clock: &Phases) -> Result<T, String> {
    heap.input = heap.from_term(&m.store, m.run_input());
    let mut state = State::new(heap);
    if trace::on("profile") || trace::on("cost") || trace::on("why") {
        state.profile = Some(vec![0; program.funcs.len()]);
    }
    let outcome = residual::run_main(&program, &mut state);
    clock.mark("run", m.store.live());
    run_reports(m, &program, &state, code);
    m.out.extend_from_slice(&state.heap.out);
    let value = finish(outcome)?;
    let result = state.heap.to_term(value, &mut m.store);
    m.teardown.end((program, state));
    Ok(result)
}

/// The value of a run's outcome, as the heap value it returns.
fn finish(outcome: Step) -> Result<Boxed, String> {
    match outcome {
        Ok(v) => Ok(v),
        Err(flow) => match *flow {
            Exit::Abort(v) => Ok(v),
            Exit::Fault(f) => Err(format!("internal error: {:?}", f.map(|v| v.shape()))),
            Exit::Tail(..) => Err("internal error: tail call escaped".into()),
        },
    }
}

/// The reports of a finished run: owners, then what `QUENCH_TRACE` asks for.
fn run_reports(m: &mut Machine, program: &Program, state: &State, code: T) {
    report::owners(m, &state.heap, program, "run");
    if let Some(counts) = &state.profile {
        if trace::on("profile") {
            report::profile(m, program, counts, code);
        }
        if trace::on("cost") {
            cost_report::counted(counts, program);
        }
        if trace::on("why") {
            why::time(m, Some(counts), code);
        }
    }
    if residual::counters::on() {
        residual::counters::report(&state.counts, &m.store, &state.heap, m.facts.retire_log.len());
    }
}

/// `--profile-check`: specializes and prints `term` exactly as `run_words` does, then reports the
/// startup times, the residual's size and the cost of its loops, without running it.
pub fn check(m: &mut Machine, term: T, clock: &Phases, warm: Warm) -> Result<(), String> {
    let printed = print_program(m, term, clock, warm, true)?;
    cost_report::report(m, &printed, clock);
    if trace::on("why") {
        why::time(m, None, printed.code);
    }
    Ok(())
}

/// Whether a report reads the partial evaluator's state after a run (`pe-state`, the origins of the
/// residual functions); the state is exported to the term side only then.
fn report_state() -> bool {
    ["residual", "loops", "profile", "why"].iter().any(|name| trace::on(name))
}

/// Specializes `term` and prints the residual, with its reports. `keep` exports the partial
/// evaluator's state to the machine (`specialize`).
pub fn print_program(m: &mut Machine, term: T, clock: &Phases, warm: Warm, keep: bool) -> Result<Printed, String> {
    let mut heap = Heap::new();
    let installs = residual::transfer(m, &mut heap);
    let plan = library::plan(m, warm)?;
    let installs = library::settle(m, &plan, &mut heap, installs);
    clock.mark("library", m.store.live());
    // The shipped form is the DSL's as built; `qc-live` reads the DSL from disk, so it is not used.
    let form = plan.pe.as_ref().filter(|_| !trace::dev("qc-live"));
    let code = specialize_kept(m, term, installs, plan.library, clock, keep, form, plan.words)?;
    clock.mark("specialize", m.store.live());
    report::residual_reports(m, code);
    let native = std::env::var_os("QUENCH_CORE_NATIVE").is_some_and(|v| v == "1");
    // The library's compiled form is restored only where the native pass does not need the printed
    // definitions (`attach_native` reads the residual's own).
    let seed = plan.code.filter(|_| !native);
    let program = residual::compile_program_seeded(&m.store, &mut heap, code, native, residual::Leaves::Inline, residual::register_default(native), seed.as_ref())?;
    clock.mark("print", m.store.live());
    report::owners(m, &heap, &program, "print");
    Ok(Printed { heap, program, code })
}

/// The residual of `term` (the first projection), after storing the closures `installs` names,
/// with the library artifact `library` seeded (`nil` for none). The partial evaluator runs on
/// words; `QUENCH_DEV=pe-eval` selects the term path, the reference.
pub fn specialize(m: &mut Machine, term: T, installs: T, library: T, clock: &Phases) -> Result<T, String> {
    specialize_kept(m, term, installs, library, clock, true, None, None)
}

/// `specialize`, exporting the partial evaluator's state only when `keep` (words path), and
/// running the partial evaluator from its compiled `form` when there is one.
fn specialize_kept(m: &mut Machine, term: T, installs: T, library: T, clock: &Phases, keep: bool, form: Option<&ProgramCode>, words: Option<std::ops::Range<usize>>) -> Result<T, String> {
    if trace::dev("pe-eval") {
        return specialize_terms(m, term, installs, library);
    }
    // Only the cached library's words path keeps residuals, and only when no report needs the partial evaluator's state.
    let key = (!keep && words.is_some()).then(|| residual_cache::key(m, term, installs)).flatten();
    if let Some(residual) = key.as_ref().and_then(|k| residual_cache::load(m, k)) {
        return Ok(residual);
    }
    let residual = pe_words::specialize(m, term, installs, library, clock, keep, form, words)?;
    if let Some(k) = key {
        residual_cache::store(m, &k, residual);
    }
    Ok(residual)
}

/// `specialize` on the term path (`QUENCH_DEV=pe-eval`): the reference, which evaluates
/// `pe-program-with` on terms.
pub fn specialize_terms(m: &mut Machine, term: T, installs: T, library: T) -> Result<T, String> {
    let quoted = m.store.app("quote", &[term]);
    let quoted_installs = m.store.app("quote", &[installs]);
    let quoted_library = m.store.app("quote", &[library]);
    let call = m.store.app("pe-program-with", &[quoted, quoted_installs, quoted_library, m.store.nil]);
    eval::eval(m, call).map_err(|f| fault_message(m, f))
}

/// The library artifact's digest: what a cached form of this binary's library is keyed by.
#[must_use]
pub fn library_digest() -> u64 {
    library::digest()
}

/// The file a cached form keyed by `key` is stored in, when the library cache is on.
#[must_use]
pub fn snapshot_file(key: &[u8]) -> Option<std::path::PathBuf> {
    library::cache_file(library::fnv(library::FNV_OFFSET, key), "snapshot.img")
}

/// The text of a fault that escaped the DSL.
#[must_use]
pub fn fault_message(m: &Machine, fault: Fault) -> String {
    match fault {
        Fault::User(t) => format!("uncaught user fault: {}", read::print(&m.store, t)),
        Fault::NotCallable(t) => format!("internal error: not callable: {}", read::print(&m.store, t)),
        Fault::Unbound(t) => format!("internal error: unbound: {}", read::print(&m.store, t)),
        other => format!("internal error: {other:?}"),
    }
}

/// The residual functions of `program` text, for reports.
fn label(program: &Program, i: usize) -> &str {
    &program.funcs[i].label
}
