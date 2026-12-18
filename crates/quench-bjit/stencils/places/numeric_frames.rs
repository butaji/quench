//! The staged frames of a row's places beyond the `Frame` impl: the property, allocation, arithmetic and numeric
//! frames over the places (`places.rs` holds the representation rules).

use super::*;

impl<V: View> crate::staged::PropertyFrame<Concrete> for Places<V> {
    type Plans = V::Plans;
    #[inline(always)]
    fn plans(&self) -> V::Plans {
        self.view.plans()
    }

    // These places have no indexed host call. A key or backing miss
    // leaves through the same edge to the enclosing frame.
    #[inline(always)]
    fn reads_index_host(&self) -> bool {
        false
    }

    #[inline(always)]
    fn field_this(&mut self, _stage: &mut Concrete, _miss: ()) -> Option<u64> {
        self.view.field_this(&self.s)
    }

    #[inline(always)]
    fn entry_field(&mut self, stage: &mut Concrete, lookup: crate::bytecode::FieldLookup) -> Option<u64> {
        self.view.entry_field(&self.s, stage, lookup)
    }

    #[inline(always)]
    fn field_get_host(
        &mut self,
        stage: &mut Concrete,
        object: u64,
        _atom: crate::bytecode::Atom,
        _site: u16,
        miss: (),
    ) -> Option<u64> {
        self.view.field_get_host(&self.s, stage, object, miss)
    }

    #[inline(always)]
    fn field_store_host(
        &mut self,
        stage: &mut Concrete,
        object: u64,
        _atom: crate::bytecode::Atom,
        _site: u16,
        value: u64,
        miss: (),
    ) -> Option<()> {
        self.view.field_store_host(&self.s, stage, object, value, miss)
    }
}

impl<V: View> crate::staged::AllocationFrame<Concrete> for Places<V> {}

impl<V: View> ArithFrame<Concrete> for Places<V> {
    /// The binary64 word of a number proof: a places proof is the Float64 `number_place` proves (the stencil
    /// target has no `quench_edge`, so its Number is the staged Float64 and not `Value<Number>`).
    type Number = Float64<u64>;

    /// ToInt32 of the operand: an int place as it is, a double truncated (`bitwise_place`).
    #[inline(always)]
    fn int32_operand(
        &mut self,
        _stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<Int32<u64>> {
        by_place!(
            self,
            operand.register_index()?,
            bitwise_place(&self.s, true)
        )
    }

    #[inline(always)]
    fn int_operand(
        &mut self,
        _stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<Int32<u64>> {
        let (register, ints) = (operand.register_index()?, self.ints);
        if let Some(word) = self.view.tagged_override(register) {
            let edge = crate::staged::FactEdge::at(crate::staged::EdgeEvent::Miss);
            return Int32::guard(&mut stage(), word, (), &edge);
        }
        by_place!(self, register, int_place(&self.s, ints))
    }

    #[inline(always)]
    fn number_operand(
        &mut self,
        _stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<Float64<u64>> {
        by_place!(self, operand.register_index()?, number_place(&self.s))
    }

    #[inline(always)]
    fn prove_number(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
        _miss: (),
    ) -> Option<Float64<u64>> {
        by_place!(self, register, number_place(&self.s))
    }

    #[inline(always)]
    fn miss(&self) {}
    #[inline(always)]
    fn int_fact(&self) -> Rep {
        Rep::Int32
    }
    #[inline(always)]
    fn number_fact(&self) -> Rep {
        Rep::Float64
    }


    #[inline(always)]
    fn tagged_number_fact(&self) -> Option<Rep> {
        V::TAGGED_NUMBERS.then_some(Rep::Tagged)
    }
}

/// Ordinary rows have no direct call record. Only the direct frame
/// implements the script protocol, independently of numeric dispatch.
pub(crate) trait StepView: View {}

impl<V: StepView> crate::staged::CallFrame<Concrete> for Places<V> {
    const CALL_FORMS: crate::staged::plan::CallForms = crate::staged::plan::CallForms::Helper;
}

impl<V: StepView> crate::staged::NumericFrame<Concrete> for Places<V> {}

// NumericFrame also covers mixed rows. A family absent from this shard
// needs only the staged trait's default answers.
#[cfg(not(stencil_family = "heap"))]
impl<V: StepView> crate::staged::EnvironmentFrame<Concrete> for Places<V> {}
#[cfg(not(stencil_family = "heap"))]
impl<V: StepView> GlobalFrame<Concrete> for Places<V> {}
#[cfg(not(stencil_family = "element"))]
impl<V: StepView> crate::staged::ElementFrame<Concrete> for Places<V> {}
