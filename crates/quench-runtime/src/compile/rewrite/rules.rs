use super::*;

/// The recipes a pair's rows imply, in recipe order. Each set above states one row property the
/// recipe relies on, so the recipe holds for every op that has it.
pub(super) fn rules_for(first: Op, second: Op) -> &'static [Recipe] {
    if second == RETURN {
        return return_rules(first);
    }
    if second == MOVE {
        return move_rules(first);
    }
    let (first_index, second_index) = (first as usize, second as usize);
    constant_rules(first_index, second_index)
        .or_else(|| access_rules(first_index, second_index))
        .unwrap_or(&[])
}

/// The recipes of `first` followed by a `Return`.
pub(super) fn return_rules(first: Op) -> &'static [Recipe] {
    // An op whose row declares a returnable result completes its function itself when a
    // `Return` of that result follows it.
    if first.result_layout().allows_return() {
        &[Recipe::ReturnResult]
    } else {
        &[]
    }
}

/// The recipes of `first` followed by a `Move`.
pub(super) fn move_rules(first: Op) -> &'static [Recipe] {
    if PLAIN_PRODUCERS.contains(first as usize) {
        &[Recipe::ProducerMove]
    } else {
        &[]
    }
}

/// The recipes of a constant producer followed by a constant's operand site.
pub(super) fn constant_rules(first_index: usize, second_index: usize) -> Option<&'static [Recipe]> {
    if CONSTANT_PRODUCERS.contains(first_index) && CONSTANT_LEFT_SITES.contains(second_index) {
        Some(&[Recipe::ConstantLeft, Recipe::ConstantRight])
    } else if CONSTANT_PRODUCERS.contains(first_index)
        && CONSTANT_RIGHT_SITES.contains(second_index)
    {
        Some(&[Recipe::ConstantRight])
    } else {
        None
    }
}

/// The recipes of a register or field access pair, with the stores and branches they fuse with.
pub(super) fn access_rules(first_index: usize, second_index: usize) -> Option<&'static [Recipe]> {
    if LOCAL_READERS.contains(first_index) && FIELD_LOOKUPS.contains(second_index) {
        Some(&[Recipe::LocalField])
    } else if FRAME_LOCAL_STORES.contains(first_index) && FRAME_LOCAL_LOADS.contains(second_index) {
        Some(&[Recipe::StoreLoadLocal])
    } else if BINARY_RESULTS.contains(first_index) && JUMPS_ON_FALSE.contains(second_index) {
        Some(&[Recipe::BinaryJumpFalse])
    } else if THIS_WRITE_SOURCES.contains(first_index) && THIS_FIELD_SINKS.contains(second_index) {
        Some(&[Recipe::GetSetThis])
    } else {
        None
    }
}

/// Whether a recipe of the selected kind fuses `[first, second]`.
pub(super) fn fuses(first: Op, second: Op, recipe: impl Fn(Recipe) -> bool) -> bool {
    rules_for(first, second).iter().any(|&rule| recipe(rule))
}

/// Whether `op` may compute its result straight into a later `Move`'s destination when nothing
/// between them touches either register (`coalesce_distant_producer_moves`): the adjacent
/// `ProducerMove` producers, and the `DISTANT_PRODUCER` rows. Some rows are not `ProducerMove`
/// producers (`MakeObjectLiteral` and `StringConcat` take a register window, which
/// `plain_producer` excludes), and the adjacent recipe keeps its own list, since it also lets a
/// producer read its new destination. The pass refuses a producer that reads either register,
/// so no row here reads the register it writes.
pub(super) fn coalesces_at_a_distance(op: Op) -> bool {
    fuses(op, MOVE, |recipe| matches!(recipe, Recipe::ProducerMove))
        || op.traits().has(Traits::DISTANT_PRODUCER)
}

pub(super) struct SuperRule {
    pub(super) pattern: &'static [Op],
    pub(super) fuse: fn(&[Instr], &mut SiteTable<'_, Superinstruction>) -> Option<Instr>,
}

/// No superinstruction rules: a fused record would carry a second meaning for its parts, so
/// `MakeConstArray`, `Binary` and `MakeObject2` run as their own generated rows.
pub(super) const SUPER_RULES: &[SuperRule] = &[];
