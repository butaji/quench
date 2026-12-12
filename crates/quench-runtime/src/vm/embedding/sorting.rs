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
        let order = self.less_order(&program, &values, comparator, truth)?;
        let sorted: Vec<RootId> = order.iter().map(|index| items[*index]).collect();
        items.copy_from_slice(&sorted);
        Ok(())
    }

    /// The stable order of `values` under the "less" rule of [`Self::embedding_sort_by_less`].
    fn less_order(
        &mut self,
        program: &Rc<ResidualProgram>,
        values: &[Value],
        comparator: Option<RootId>,
        truth: TruthRule,
    ) -> Result<Vec<usize>, JsError> {
        let mut order: Vec<usize> = (0..values.len()).collect();
        match comparator {
            Some(comparator) => {
                let callee = self.embedding_value(comparator)?;
                self.with_prepared_callback(callee, Value::UNDEFINED, |vm, prepared| {
                    super::super::sort::try_stable_sort_by(&mut order, |left, right| {
                        let less =
                            vm.call_prepared(program, prepared, &[values[*right], values[*left]])?;
                        Ok(after(vm.truthy_under(less, truth)))
                    })
                })?;
            }
            None => super::super::sort::try_stable_sort_by(&mut order, |left, right| {
                let less = self.binary(
                    program,
                    RelationalOperator::LessThan as u32,
                    values[*right],
                    values[*left],
                )?;
                Ok(after(self.truthy(less)))
            })?,
        }
        Ok(order)
    }
}

/// `compare(a, b)` is Greater exactly when `b` is less than `a`: a stable sort then keeps every
/// "not less" pair in place.
fn after(less: bool) -> Ordering {
    if less {
        Ordering::Greater
    } else {
        Ordering::Less
    }
}
