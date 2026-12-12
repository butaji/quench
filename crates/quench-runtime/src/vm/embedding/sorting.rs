//! embedding API: sorting by a "less" order, as a host library's sort asks it (Lua's
//! `table.sort`). The comparisons run as the runtime's own sort runs a comparator: one prepared
//! call each, holding no root, so a sort's cost and footprint are the runtime's, not the host's.

use super::super::operations::RelationalOperator;
use super::*;
use crate::staged::TruthRule;
use std::cmp::Ordering;

impl Vm {
    /// Orders `items` (rooted by the caller) so none is "less" than one before it: less is
    /// `comparator(a, b)`'s truth under `truth`, or the `<` operator without a comparator.
    pub(crate) fn embedding_sort_by_less(
        &mut self,
        items: &mut [RootId],
        comparator: Option<RootId>,
        truth: TruthRule,
    ) -> Result<(), JsError> {
        let program = self.embedding_program()?;
        let values = items
            .iter()
            .map(|item| self.embedding_value(*item))
            .collect::<Result<Vec<_>, _>>()?;
        let mut order: Vec<usize> = (0..values.len()).collect();
        match comparator {
            Some(comparator) => {
                self.order_by_comparator(&program, &mut order, &values, comparator, truth)?
            }
            None => self.order_by_less_than(&program, &mut order, &values)?,
        }
        let sorted: Vec<RootId> = order.iter().map(|index| items[*index]).collect();
        items.copy_from_slice(&sorted);
        Ok(())
    }

    /// Stably orders the indices of `values` by the truth of `comparator(a, b)` under `truth`,
    /// with one prepared callback for every comparison.
    fn order_by_comparator(
        &mut self,
        program: &ResidualProgram,
        order: &mut [usize],
        values: &[Value],
        comparator: RootId,
        truth: TruthRule,
    ) -> Result<(), JsError> {
        let callee = self.embedding_value(comparator)?;
        self.with_prepared_callback(callee, Value::UNDEFINED, |vm, prepared| {
            super::super::sort::try_stable_sort_by(order, |left, right| {
                let less = vm.call_prepared(program, prepared, &[values[*right], values[*left]])?;
                Ok(ordering_of_less(vm.truthy_under(less, truth)))
            })
        })
    }

    /// Stably orders the indices of `values` by the `<` operator.
    fn order_by_less_than(
        &mut self,
        program: &ResidualProgram,
        order: &mut [usize],
        values: &[Value],
    ) -> Result<(), JsError> {
        super::super::sort::try_stable_sort_by(order, |left, right| {
            let less = self.binary(
                program,
                RelationalOperator::LessThan as u32,
                values[*right],
                values[*left],
            )?;
            Ok(ordering_of_less(self.truthy(less)))
        })
    }
}

/// `compare(a, b)` is Greater exactly when `b` is less than `a`: a stable sort then keeps every
/// "not less" pair in place.
fn ordering_of_less(less: bool) -> Ordering {
    if less {
        Ordering::Greater
    } else {
        Ordering::Less
    }
}
