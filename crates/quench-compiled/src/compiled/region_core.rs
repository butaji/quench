//! The common native region core: the region builder, its call context and interrupt check, and the body that frontends build on it.

use super::*;
use quench_runtime::staged::emitted_words;
use quench_stack::lazy::{Block, Lazy};
use std::convert::Infallible;
use std::marker::PhantomData;

/// The block a flag check that finds termination requested leaves to, created on first need.
pub(super) struct Termination<'b>(PhantomData<Builder<'b>>);

impl<'b> Block for Termination<'b> {
    type Source = ();
    type Ready = ir::Block;
    type Ctx<'c> = &'c mut Builder<'b> where Self: 'c;
    type Error = Infallible;

    fn materialize((): &(), builder: &mut Builder<'b>) -> Result<ir::Block, Infallible> {
        Ok(builder.create_block())
    }
}

/// The common native region core: builder, call context, interrupt check and its
/// termination block. Frontends keep their own state representation and exit semantics.
pub struct RegionCore<'b> {
    pub(super) builder: Builder<'b>,
    pub(super) context: ir::Value,
    /// The VM's poll page when every entry runs through the fault-resuming trampoline.
    pub(super) poll: Option<ir::Value>,
    /// Where a flag check that finds termination requested goes; the frontend fills it with
    /// the terminated status (`TERMINATED_STATUS`).
    pub(super) termination_block: Lazy<Termination<'b>>,
}

impl<'b> RegionCore<'b> {
    /// The builder the machine primitives emit into.
    pub(crate) fn machine(&mut self) -> &mut Builder<'b> {
        &mut self.builder
    }

    #[quench_macros::test_visible]
    pub(super) fn new(
        mut builder: Builder<'b>,
        context: ir::Value,
        poll: Option<i64>,
    ) -> Self {
        let poll = poll.map(|_| native_interrupt_pointer(&mut builder, context, true));
        Self {
            builder,
            context,
            poll,
            termination_block: Lazy::new(()),
        }
    }

    #[quench_macros::test_visible]
    pub(super) fn into_builder(self) -> Builder<'b> {
        self.builder
    }

    /// Checks for a termination request: a read of the poll page, which faults once one is
    /// made and resumes as the terminated status (`guard_fault`), else the shared back-edge poll
    /// (`staged::poll::back_edge_poll`) of the context's flag, which leaves to `termination_block`.
    #[quench_macros::test_visible]
    pub(super) fn interrupt_safepoint(&mut self) {
        if let Some(poll) = self.poll {
            // The read faults once termination is requested, and the fault resumes as the
            // termination (`guard_fault`). Atomic, so it is neither merged nor dropped.
            emitted_words::atomic_load(
                &mut self.builder,
                quench_runtime::staged::machine::Lane::I8,
                MemFlagsData::trusted(),
                poll,
            );
            return;
        }
        let context = self.context;
        let flag = native_interrupt_pointer(&mut self.builder, context, false);
        let Ok(&mut termination) = self.termination_block.demand_mut(&mut self.builder);
        quench_runtime::staged::poll::back_edge_poll(
            &mut object_slots::emit(&mut self.builder),
            flag,
            termination,
        )
        .expect("a guard always emits");
    }
}

impl<'b> Deref for RegionCore<'b> {
    type Target = Builder<'b>;

    fn deref(&self) -> &Self::Target {
        &self.builder
    }
}

impl<'b> DerefMut for RegionCore<'b> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.builder
    }
}

/// Scalar Wasm and speculative JS numeric register views layered on the common region core.
///
/// Each requested `(register, ty)` view is declared on first use; `float_views`, when set, skips
/// unused `F32`/`F64` SSA variables and bitcasts on integer-only registers.
pub struct Body<'b> {
    pub(super) core: RegionCore<'b>,
    /// Per register and view type, declared on first use.
    pub(super) variables: Vec<[Option<Variable>; VIEW_TYPES.len()]>,
    /// Per-register bitmask (`1 << view(F32|F64)`) of float views ever read.
    pub(super) float_views: Vec<u8>,
    /// Whether i32 views retain an unsigned address offset or a signed scalar.
    pub(super) int32_extension: Int32Extension,
    /// Each i32 read from a register's view, by the extended value it was read from.
    pub(super) extended: SecondaryMap<ir::Value, PackedOption<ir::Value>>,
}

/// The interpretation of a register's i32 view and its widening at consumers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Int32Extension {
    /// A Wasm i32 is an unsigned address offset.
    Zero,
    /// A JS Number held as an i32 stays narrow; an element access sign-extends it.
    Sign,
}

impl<'b> Body<'b> {
    pub(super) fn with_float_views(
        builder: Builder<'b>,
        context: ir::Value,
        poll: Option<i64>,
        int32_extension: Int32Extension,
        float_views: Vec<u8>,
    ) -> Self {
        Self {
            core: RegionCore::new(builder, context, poll),
            variables: Vec::new(),
            float_views,
            int32_extension,
            extended: SecondaryMap::new(),
        }
    }

    #[quench_macros::test_visible]
    pub(super) fn into_builder(self) -> Builder<'b> {
        self.core.into_builder()
    }

    /// Whether `register` may ever be read through its `ty` view.
    pub(super) fn needs_view(&self, register: Register, ty: quench_runtime::WasmType) -> bool {
        use quench_runtime::WasmType::{F32, F64};
        if !matches!(ty, F32 | F64) {
            return true;
        }
        (self.float_views.get(register.index()).copied().unwrap_or(0) & (1u8 << view(ty))) != 0
    }

    /// The register's SSA variable for `ty`, declared on first use.
    pub(super) fn view_var(
        &mut self,
        register: Register,
        ty: quench_runtime::WasmType,
    ) -> Variable {
        let index = register.index();
        if self.variables.len() <= index {
            self.variables.resize(index + 1, [None; VIEW_TYPES.len()]);
        }
        let slot = view(ty);
        if let Some(var) = self.variables[index][slot] {
            return var;
        }
        let ir_ty = view_ir(ty, self.int32_extension);
        let var = self.core.builder.declare_var(ir_ty);
        self.variables[index][slot] = Some(var);
        var
    }

    /// The register's value viewed as `ty`.
    pub(super) fn read(&mut self, register: Register, ty: quench_runtime::WasmType) -> ir::Value {
        use quench_runtime::staged::machine::{Lane, Unary};
        debug_assert!(self.needs_view(register, ty), "read unmasked view {ty:?} of {register:?}");
        let variable = self.view_var(register, ty);
        let stored = self.builder.use_var(variable);
        if ty != quench_runtime::WasmType::I32 || self.int32_extension == Int32Extension::Sign {
            return stored;
        }
        let value = emitted_words::unary(self.machine(), Unary::Narrow(Lane::I32), stored);
        self.extended[value] = stored.into();
        value
    }

    /// `value`, an i32, extended to 64 bits as `extension` does: the i32 view it was read
    /// from, if the view holds it so.
    pub(super) fn extend(&mut self, value: ir::Value, extension: Int32Extension) -> ir::Value {
        use quench_runtime::staged::machine::{Lane, Unary};
        match self.extended[value].expand() {
            Some(wide) if extension == self.int32_extension => wide,
            _ => match extension {
                Int32Extension::Zero => {
                    emitted_words::unary(self.machine(), Unary::ZeroExtend(Lane::I64), value)
                }
                Int32Extension::Sign => {
                    emitted_words::unary(self.machine(), Unary::SignExtend(Lane::I64), value)
                }
            },
        }
    }

    /// `value`, an i32, zero-extended to 64 bits.
    pub(super) fn zero_extend(&mut self, value: ir::Value) -> ir::Value {
        self.extend(value, Int32Extension::Zero)
    }

    /// The stored form of `value` in the register's view as `ty` (`view_ir`).
    pub(super) fn view_value(
        &mut self,
        ty: quench_runtime::WasmType,
        value: ir::Value,
    ) -> ir::Value {
        match ty {
            quench_runtime::WasmType::I32 if self.int32_extension == Int32Extension::Zero => {
                self.zero_extend(value)
            }
            _ => value,
        }
    }

    /// Define the register as `value` of type `ty`, emitting only views that can be read.
    pub(super) fn write(&mut self, register: Register, ty: quench_runtime::WasmType, value: ir::Value) {
        use quench_runtime::staged::machine::Unary;
        if self.needs_view(register, ty) {
            let stored = self.view_value(ty, value);
            let variable = self.view_var(register, ty);
            self.builder.def_var(variable, stored);
        }
        let other = counterpart(ty);
        if self.needs_view(register, other) {
            let converted = emitted_words::unary(
                self.machine(),
                Unary::Bitcast(emit_machine::of_in_lane(scalar_ir(other))),
                value,
            );
            let converted = self.view_value(other, converted);
            let variable = self.view_var(register, other);
            self.builder.def_var(variable, converted);
        }
    }

    #[quench_macros::test_visible]
    pub(super) fn interrupt_safepoint(&mut self) {
        self.core.interrupt_safepoint();
    }
}

impl<'b> Deref for Body<'b> {
    type Target = RegionCore<'b>;

    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

impl<'b> DerefMut for Body<'b> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.core
    }
}
