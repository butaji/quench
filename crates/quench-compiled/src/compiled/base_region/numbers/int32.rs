use super::*;

/// Per row, whether each operand (`a`, `b`) is an int32 on every path into it: the int32 counterpart of
/// `proven_operands`, over the same rows and entries.
///
/// Soundness: the frame slots change only through the registers a row writes (`dst`, `also`), the premise
/// `proven_operands` relies on. A slot holds an int32 only where its entry seed says so (a MemInt or int32 pinned
/// web, or a parameter the caller's key proves an int32), or where the last write to it stored an int32 word: a copy
/// or constant of an int32, a call whose callees' return fact is an int32 (`Decoded::returns`), or a row whose result
/// is always an int32 and which continues in its stencil (`yields_int32`). Every other write kills the fact, and a
/// meet keeps only the slots all paths hold.
pub fn proven_int_operands(
    span: &Span,
    decoded: &[Decoded],
    reached: &BitSet,
    homes: &Homes,
    webs: &Webs,
    key: &ArgFacts,
    ending: Ending,
    entries: &[(u32, u32)],
) -> Vec<(bool, bool)> {
    let state = solve(
        span,
        decoded,
        ending,
        entries,
        |row| int_entry_state(span, homes, webs, key, row),
        |k, held| int_transfer(homes, &decoded[k], held),
    );
    let is_int = |k: usize, source: Option<Source>| reads_int32(reached, homes, &state, k, source);
    decoded
        .iter()
        .enumerate()
        .map(|(k, row)| (is_int(k, row.a), is_int(k, row.b)))
        .collect()
}

/// Whether `source`, read by row `k`, is a register that holds an int32 on every path into `k`.
fn reads_int32(
    reached: &BitSet,
    homes: &Homes,
    state: &[Option<HeldSlots>],
    k: usize,
    source: Option<Source>,
) -> bool {
    match source {
        Some(Source::Register(web)) => {
            reached.contains(k)
                && state[k]
                    .as_ref()
                    .is_some_and(|held| held.contains(homes.original(web).index()))
        }
        _ => false,
    }
}

/// The int32 state an entry at `row` holds: the slots of its live webs whose home is an int32 (a MemInt slot or an
/// int32 pin), which the entry holds as an int32 word, and the parameters `key` proves an int32 (argument `k` is
/// register `k`), which the caller's guarantee makes a tagged int word with no test.
fn int_entry_state(span: &Span, homes: &Homes, webs: &Webs, key: &ArgFacts, row: usize) -> HeldSlots {
    held_at_entry(span, homes, webs, row, |place, slot| {
        place.holds_int32() || key.at(slot).is_int32()
    })
}

/// Whether a numeric kind's result is an int32 on every operand the row continues on: the bitwise, shift and
/// `Math.imul`/`Math.clz32` kinds, whose results are ToInt32 values. Unsigned shift, addition, subtraction and the
/// no-overflow kinds may yield a number no int32 holds.
fn yields_int32(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::And | Kind::Or | Kind::Xor | Kind::Shl | Kind::Shr | Kind::Imul | Kind::Clz32
    )
}

/// The int32 state after `row` from `held`. A copy or constant keeps its source's int32-ness; a row `yields_int32`
/// writes an int32; anything else writes an unknown value.
fn int_transfer(homes: &Homes, row: &Decoded, held: &HeldSlots) -> HeldSlots {
    let mut out = write_state(
        homes,
        row,
        held,
        |value| value.as_int().is_some(),
        || yields_int32(row.kind),
    );
    let returns_int32 = matches!(row.step, Some(Step::Call(_))) && row.returns.is_int32();
    if let (true, Some(dst)) = (returns_int32, row.dst) {
        out.insert_growing(homes.original(dst).index());
    }
    out
}
