//! Which loops get a guarded copy, and which of their accesses it covers (`loop_copy` emits the copies). A loop with a
//! summary is versioned where no other summarized loop lies in its span, so the spans of the versioned loops are
//! disjoint. A covered access is one whose array holds the same kind at the head and at the access, with a length the
//! guard reads: a growing array's or a union of growing arrays' header, or a literal's count (`loop_access`).
use super::heap;
use super::kinds::{self, FunctionKinds, Val};
use super::loop_access::{self, Access, Counter, Guard};
use super::loop_forms;
use super::lower::Module;

/// A loop a guarded copy covers: its span, its counter, the guards its covered accesses need, and the pcs of those accesses.
#[derive(Clone, Debug)]
pub(super) struct Version {
    pub(super) head: usize,
    pub(super) latch: usize,
    pub(super) counter: Counter,
    pub(super) guards: Vec<Guard>,
    /// The pcs of the covered accesses, ascending.
    pub(super) covered: Vec<usize>,
    /// The covered accesses themselves, in pc order (`loop_step` addresses the stepped ones).
    pub(super) accesses: Vec<Access>,
    /// The register forms before each pc of the span (`loop_access::Summary::forms`).
    pub(super) forms: Vec<Option<loop_forms::Forms>>,
}

/// Each function's loop summaries (`summarize`) over its settled kinds: the emitter alone reads them, once.
pub(super) fn summarize_all(
    (program, bodies): (&quench_runtime::ResidualProgram, &super::bodies::Bodies),
    functions: &mut [Option<kinds::FunctionKinds>],
    facts: &super::heap::Facts,
) {
    let tables: Vec<Option<loop_access::Table>> = (0..functions.len())
        .map(|index| {
            let known = functions[index].as_ref()?;
            let function = index as u32;
            let cx = kinds::Context {
                program,
                bodies,
                functions,
                registers: bodies.registers(function),
                function,
                this: &known.this,
                facts,
            };
            Some(loop_access::summarize(
                &cx,
                program.function(bodies.origin(function)),
                bodies.code(function),
                &known.states,
            ))
        })
        .collect();
    for (known, table) in functions
        .iter_mut()
        .flatten()
        .zip(tables.into_iter().flatten())
    {
        known.loops = table;
    }
}

/// The versions of the function: one per loop with a summary that covers an access and holds no other summarized loop.
pub(super) fn plan(module: &Module<'_>, kinds: &FunctionKinds) -> Vec<Version> {
    let summaries: Vec<(usize, &loop_access::Summary)> = kinds
        .loops
        .iter()
        .enumerate()
        .filter_map(|(head, summary)| summary.as_ref().map(|summary| (head, summary)))
        .collect();
    summaries
        .iter()
        .filter(|&&(head, summary)| {
            !summaries
                .iter()
                .any(|&(other, _)| (head + 1..=summary.latch).contains(&other))
        })
        .filter_map(|&(head, summary)| version(module, kinds, (head, summary)))
        .collect()
}

/// The version of the loop `(head, summary)`, if it covers an access.
fn version(
    module: &Module<'_>,
    kinds: &FunctionKinds,
    (head, summary): (usize, &loop_access::Summary),
) -> Option<Version> {
    let covered: Vec<Access> = summary
        .accesses
        .iter()
        .filter(|access| covers(module, kinds, head, access))
        .copied()
        .collect();
    if covered.is_empty() {
        return None;
    }
    Some(Version {
        head,
        latch: summary.latch,
        counter: summary.counter,
        guards: loop_access::guards_of(&covered),
        covered: covered.iter().map(|access| access.pc).collect(),
        forms: summary.forms.clone(),
        accesses: covered,
    })
}

/// Whether the access's array holds the same kind at the head and at the access, with a length the guard can read.
fn covers(module: &Module<'_>, kinds: &FunctionKinds, head: usize, access: &Access) -> bool {
    let state = |pc: usize| kinds.states.get(pc).and_then(Option::as_ref);
    let (Some(at), Some(entry)) = (state(access.pc), state(head)) else {
        return false;
    };
    let array = usize::from(access.array);
    match (at.get(array), entry.get(array)) {
        (Some(kind), Some(entry_kind)) if kind == entry_kind => length_known(module, kind),
        _ => false,
    }
}

/// Whether the guard knows the length of an array of `kind`: a growing array's or a union of growing arrays' header
/// holds it, a literal's is its count.
fn length_known(module: &Module<'_>, kind: &Val) -> bool {
    let facts = &module.analysis.facts;
    match kind {
        Val::Array(function, pc) => {
            let site = (*function, *pc);
            facts.grown(site).is_some()
                || heap::literal_length(&module.analysis.bodies, facts, site).is_some()
        }
        Val::Arrays(sites) => sites.get().iter().all(|site| facts.grown(*site).is_some()),
        _ => false,
    }
}
