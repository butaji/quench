//! Opcode projections of a function's packed code and wide records.

use super::{Function, Op, WideInstruction};

impl Function {
    /// Instructions in program order, following each wide reference.
    /// The full validation fold reports undecodable references separately.
    pub(crate) fn instructions_of<'a>(
        &'a self,
        wanted: impl Fn(Op) -> bool + 'a,
    ) -> impl Iterator<Item = WideInstruction> + 'a {
        self.selected_code::<true>(wanted)
    }

    /// Order-independent queries on the entire storage, including unreferenced
    /// wide records. A wide reference contributes no additional instruction.
    pub(crate) fn stored_instructions_of<'a>(
        &'a self,
        wanted: impl Fn(Op) -> bool + Copy + 'a,
    ) -> impl Iterator<Item = WideInstruction> + 'a {
        self.selected_code::<false>(wanted)
            .chain(self.wide.iter().copied().filter(move |i| wanted(i.op())))
    }

    /// Project before decoding. Only a selected narrow instruction needs
    /// widening. The caller fixes whether the scan follows wide references.
    fn selected_code<'a, const FOLLOW: bool>(
        &'a self,
        wanted: impl Fn(Op) -> bool + 'a,
    ) -> impl Iterator<Item = WideInstruction> + 'a {
        self.code.iter().filter_map(move |&packed| {
            if packed.is_wide() {
                if !FOLLOW {
                    return None;
                }
                let wide = self.wide.get(packed.wide_index())?;
                return wanted(wide.op()).then_some(*wide);
            }
            wanted(packed.op()).then(|| self.widened(packed))
        })
    }

    /// Shared by the unvalidated layout checks and the cached function fact.
    pub(super) fn stores_closure(&self) -> bool {
        self.stored_instructions_of(Op::makes_closure).next().is_some()
    }
}
