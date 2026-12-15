use super::*;

/// The wide group of an instruction's operands: every wide use and definition joins one node, and
/// the neutral uses are covered without one. Returns the covered uses and definitions, and the group.
fn wide_coverage(
    classes: &mut Classes,
    defined: &[Option<u32>],
    row: &[Option<u32>],
    wide_uses: &[Register],
    wide_definitions: &[Register],
    neutral_uses: &[Register],
) -> (RegisterSet, RegisterSet, u32) {
    let mut covered_uses = RegisterSet::default();
    let mut covered_definitions = RegisterSet::default();
    for &register in neutral_uses {
        covered_uses.insert(register.index());
    }
    let wide = classes.add();
    for &register in wide_uses {
        let node = row
            .get(register.index())
            .copied()
            .flatten()
            .unwrap_or_else(|| classes.add());
        classes.union(node, wide);
        covered_uses.insert(register.index());
    }
    for &register in wide_definitions {
        if let Some(node) = defined.get(register.index()).copied().flatten() {
            classes.union(node, wide);
        }
        covered_definitions.insert(register.index());
    }
    (covered_uses, covered_definitions, wide)
}

/// The coverage of a copy: its destination's node joins each source's, where the destination is
/// defined. A use of a source not live on entry reads a value no definition reached: a fresh node.
fn copy_coverage(
    classes: &mut Classes,
    defined: &[Option<u32>],
    row: &[Option<u32>],
    destination: Register,
    sources: &[Register],
) -> (RegisterSet, RegisterSet) {
    let mut covered_uses = RegisterSet::default();
    let mut covered_definitions = RegisterSet::default();
    if let Some(node) = defined.get(destination.index()).copied().flatten() {
        for &source in sources {
            let from = row
                .get(source.index())
                .copied()
                .flatten()
                .unwrap_or_else(|| classes.add());
            classes.union(node, from);
            covered_uses.insert(source.index());
        }
        covered_definitions.insert(destination.index());
    }
    (covered_uses, covered_definitions)
}

/// The nodes of one instruction's roles: the wide group of its operands, and the nodes of its
/// copied or neutral registers. Returns the registers whose uses and definitions it covers, and
/// its wide group if it has one.
pub(super) fn role_coverage(
    classes: &mut Classes,
    defined: &[Option<u32>],
    row: &[Option<u32>],
    roles: &Option<Roles>,
    definitions: RegisterSet,
) -> (RegisterSet, RegisterSet, Option<u32>) {
    match roles {
        Some(Roles::Wide {
            uses: wide_uses,
            definitions: wide_definitions,
            neutral_uses,
        }) => {
            let (covered_uses, covered_definitions, wide) = wide_coverage(
                classes,
                defined,
                row,
                wide_uses,
                wide_definitions,
                neutral_uses,
            );
            (covered_uses, covered_definitions, Some(wide))
        }
        Some(Roles::Copy {
            destination,
            sources,
        }) => {
            let (covered_uses, covered_definitions) =
                copy_coverage(classes, defined, row, *destination, sources);
            (covered_uses, covered_definitions, None)
        }
        Some(Roles::Neutral) => (RegisterSet::default(), definitions, None),
        None => (RegisterSet::default(), RegisterSet::default(), None),
    }
}
