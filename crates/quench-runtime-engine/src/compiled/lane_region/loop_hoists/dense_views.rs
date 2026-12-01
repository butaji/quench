use super::*;

impl Lowering<'_, '_> {
    /// Reloads the double view of an array whose elements are doubles into its variables.
    pub(super) fn reload_double_view(&mut self, variables: ArrayVariables, bits: ir::Value) {
        let (values, length) =
            super::super::emit_double_array_reload(&mut self.builder, self.values.payload, bits);
        self.builder.def_var(variables.values, values);
        self.builder.def_var(variables.length, length);
    }

    /// The dense view of the array `bits` holds, proved on the loop's entering edge: its backing's others, and the
    /// prototypes' lack of an index where the loop searches.
    pub(in super::super) fn hoist_dense_view(
        &mut self,
        array: LoopArray,
        bits: ir::Value,
        variables: ArrayVariables,
        exit: ir::Block,
    ) {
        let view = super::super::emit_dense_array_view(
            &mut self.builder,
            self.values.payload,
            bits,
            array.writable,
            exit,
        );
        if self.int32_loop(array) {
            // An int32 loop keeps the backing's exact count of others, which is zero: guarded here
            // before any mark, and kept by its int32 stores (`int32_loop`), so the view marks nothing.
            let others = {
                let mut stage = super::super::object_slots::emit(&mut self.builder);
                stage.load_u32(
                    quench_runtime::staged::region::Region::Elements.mutable(),
                    view.values,
                    quench_runtime::tier_surface::OTHERS_FROM_VALUES,
                )
            };
            let none = self.raw_compare_imm(Relation::Equal, others, 0);
            emit_js_guard(&mut self.builder, none, exit);
        } else {
            self.mark_dense_view(array, view, exit);
        }
        self.builder.def_var(variables.values, view.values);
        self.builder.def_var(variables.length, view.length);
        let unproved = self.raw_const(Lane::I32, 0);
        self.builder.def_var(variables.room, unproved);
        self.clear_searched_prototypes(array, variables);
    }
}
