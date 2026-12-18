//! The generated compiler against qc.qc on every QuenchCode program in the repository.

use super::*;
use crate::qc::compile::compile_chunk;

const QC_INTERP: &str = concat!(include_str!("../../../qc/interp-core.qc"), include_str!("../../../qc/qc-interp.qc"));

const PROGRAMS: &[(&str, &str)] = &[
    ("block", include_str!("../../../qc/block.qc")),
    ("interp-core", include_str!("../../../qc/interp-core.qc")),
    ("qc-interp", QC_INTERP),
    ("mix-prelude", include_str!("../../../qc/mix-prelude.qc")),
    ("mix-spec", include_str!("../../../qc/mix-spec.qc")),
    ("mix-fold", include_str!("../../../qc/mix-fold.qc")),
    ("mix-resolve", include_str!("../../../qc/mix-resolve.qc")),
    ("mix-bta", include_str!("../../../qc/mix-bta.qc")),
    ("lua-scope", include_str!("../../../qc/lua-scope.qc")),
    ("lua-expr", include_str!("../../../qc/lua-expr.qc")),
    ("lua", include_str!("../../../qc/lua.qc")),
    ("forms", include_str!("../forms.qc")),
    ("qc", include_str!("../qc.qc")),
    ("qc-ops", include_str!("../qc-ops.qc")),
];

/// Per function (depth first): instructions of `a` and `b`, which must have one shape.
fn pairs(a: &Proto, b: &Proto, out: &mut Vec<(String, usize, usize)>) {
    out.push((b.name.clone(), a.code.len(), b.code.len()));
    for (x, y) in a.protos.iter().zip(&b.protos) {
        pairs(x, y, out);
    }
}

#[test]
fn first_projection_over_all_programs() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, QC_INTERP, "qc-interp").unwrap();
    let ann = {
        let prog = data(&mut vm, QC_INTERP).unwrap();
        let entry = vm.string(b"qi-run");
        let division = list(&mut vm, &[Value::FALSE]);
        let ann = call(&mut vm, "bta", &[prog, entry, division]).unwrap();
        vm.registry.push(ann);
        ann
    };
    for &(name, src) in PROGRAMS {
        let prog = data(&mut vm, src).unwrap();
        let svals = list(&mut vm, &[prog]);
        let prefix = vm.string(b"t");
        let r = match call(&mut vm, "specialize", &[ann, svals, prefix]) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{name}: mix: {e}");
                continue;
            }
        };
        vm.registry.push(r);
        let t = text(&mut vm, r);
        std::fs::write(format!("/tmp/claude-0/p1-{name}.qc"), &t).ok();
        let residual = match compile_chunk(&mut vm, &reader::read_all(t.as_bytes()).unwrap(), name) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{name}: block compile: {e}");
                continue;
            }
        };
        let direct = boot::compile(&mut vm, qc, src.as_bytes(), name).unwrap();
        let mut ps = Vec::new();
        let guest = &residual.protos[0];
        eprintln!("{name}: shape {} vs {} protos", guest.protos.len(), direct.protos.len());
        pairs(guest, &direct, &mut ps);
        let worse: Vec<_> = ps.iter().filter(|p| p.1 > p.2).collect();
        let (a, b): (usize, usize) = ps.iter().fold((0, 0), |s, p| (s.0 + p.1, s.1 + p.2));
        eprintln!("{name}: {} functions, {a} vs {b} instructions, worse: {worse:?}", ps.len());
    }
}
