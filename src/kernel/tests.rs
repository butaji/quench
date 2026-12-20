//! The laws of KQ's analyses (qc/kernel/infer.qc): each corpus program types as its first line says.

use crate::laws;
use crate::qc::algebra::source;
use crate::qc::mix::{call, data, load_source, shown};
use crate::qc::{built, mixrt, primitives};
use crate::vm::Vm;

laws! {

const INFER: &str = "qc/kernel/infer.qc";
/// The corpus's directory among the compiled-in sources.
const CORPUS: &str = "qc/kernel/infer-tests/";

/// A VM with the primitives and the runtime, and the inference loaded.
fn infer_vm() -> Vm {
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    mixrt::register(&mut vm);
    load_source(&mut vm, &source(INFER).unwrap(), INFER).unwrap_or_else(|e| panic!("{INFER}: {e}"));
    vm
}

/// The corpus programs in name order, as the binary carries them: each one's path, the printed
/// type its first line expects, and its source.
fn corpus() -> Vec<(&'static str, String, &'static str)> {
    built::FILES
        .iter()
        .filter(|(path, _)| path.starts_with(CORPUS))
        .map(|(path, src)| {
            let expected = src.lines().next().and_then(|line| line.strip_prefix("; :: ")).unwrap_or_else(|| panic!("{path}: no `; :: ` header")).to_string();
            (*path, expected, *src)
        })
        .collect()
}

/// Every corpus program's inferred (TYPE EFFECTS) is its header's.
#[law]
fn infer_corpus() {
    let mut vm = infer_vm();
    let programs = corpus();
    assert!(!programs.is_empty(), "no programs in {CORPUS}");
    let mut failures = Vec::new();
    for (path, expected, src) in programs {
        let forms = data(&mut vm, src).unwrap_or_else(|e| panic!("{path}: {e}"));
        let got = call(&mut vm, "infer-file", &[forms]).unwrap_or_else(|e| panic!("{path}: {e}"));
        let got = shown(&mut vm, got);
        if got != expected {
            failures.push(format!("{path}: expected `{expected}`, got `{got}`"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

}
