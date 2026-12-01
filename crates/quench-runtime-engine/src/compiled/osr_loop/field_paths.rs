use super::*;

/// The path a `GetField` reads, a register base that `held` names (`held_registers`) read
/// through the path that gave it its value; a nested site (`FieldLookup::Site`) is its steps.
pub(super) fn field_path(
    instruction: WideInstruction,
    sites: &[FieldSite],
    held: &std::collections::BTreeMap<Register, FieldPath>,
) -> Option<FieldPath> {
    (quench_runtime::staged::reads_named_field(instruction.op())
        && instruction.result_flags() == 0)
        .then_some(())?;
    let from = |base: FieldBase| path_from_base(base, held);
    match instruction.field_lookup()? {
        FieldLookup::Atom {
            atom,
            base,
            cache_site,
        } => {
            let mut path = from(base)?;
            path.steps.push((atom, cache_site));
            Some(path)
        }
        FieldLookup::Site(index) => {
            let site = sites.get(index)?;
            site.sink.is_none().then_some(())?;
            let mut path = from(site.base)?;
            path.steps.push(site.first);
            path.steps.extend(site.second);
            Some(path)
        }
    }
}

/// The path a field base starts: `this`, or the path `held` gives its register, else the register itself.
pub(super) fn path_from_base(
    base: FieldBase,
    held: &std::collections::BTreeMap<Register, FieldPath>,
) -> Option<FieldPath> {
    if base == FieldBase::THIS {
        return Some(FieldPath {
            root: FieldReceiver::This,
            steps: Vec::new(),
        });
    }
    let register = base.register_index()?;
    Some(held.get(&register).cloned().unwrap_or(FieldPath {
        root: FieldReceiver::Register(register),
        steps: Vec::new(),
    }))
}
