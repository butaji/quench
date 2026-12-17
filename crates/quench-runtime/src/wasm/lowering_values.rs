//! Lowering of register locals, constants, globals and calls.

use crate::wasm::unsupported::WasmUnsupported;
use super::*;
use crate::bitset::BitSet;

impl Lowering<'_> {
    /// Give register locals their defaults with one fill per run of locals that
    /// share a default. A local whose first use is an unconditional top-level
    /// `local.set` or `local.tee` is always written before it is read.
    pub(super) fn fill_register_locals(
        &mut self,
        base: Register,
        params: u16,
        locals: &[wasmparser::ValType],
        assigned_first: &BitSet,
    ) -> Result<(), Diagnostic> {
        let mut run: Option<(Register, u16, u32)> = None;
        for (index, ty) in locals.iter().copied().enumerate() {
            let register = base.offset(params + index as u16);
            let constant = self.local_default(ty, assigned_first.contains(index))?;
            match (run, constant) {
                (Some((start, count, value)), Some(constant))
                    if value == constant && start.offset(count) == register =>
                {
                    run = Some((start, count + 1, value));
                }
                (_, constant) => {
                    if let Some((start, count, value)) = run {
                        self.emit_emission(wasm_emit::fill_registers(start, count, value))?;
                    }
                    run = constant.map(|constant| (register, 1, constant));
                }
            }
        }
        if let Some((start, count, value)) = run {
            self.emit_emission(wasm_emit::fill_registers(start, count, value))?;
        }
        Ok(())
    }

    /// The constant a local of type `ty` starts from, when it is defaulted: none when its first
    /// use is a write, and none when activations already start it at its default.
    fn local_default(
        &mut self,
        ty: wasmparser::ValType,
        assigned_first: bool,
    ) -> Result<Option<u32>, Diagnostic> {
        // Activations start every register at i32 zero (see `InitialRegister`), which is
        // already the i32 and f32 default.
        let starts_at_default = matches!(ty, wasmparser::ValType::I32 | wasmparser::ValType::F32);
        if ty.is_defaultable() && !assigned_first && !starts_at_default {
            Ok(Some(self.default_constant(ty)?))
        } else {
            Ok(None)
        }
    }

    #[inline]
    pub(super) fn load_i32(&mut self, result: Register, value: i32) -> Result<(), Diagnostic> {
        self.load_scalar(result, WasmValue::I32(value))
    }

    #[inline]
    pub(super) fn append_constant(&mut self, value: Constant) -> Result<u32, Diagnostic> {
        self.constants
            .intern(self.settled_constants, value)
            .ok_or_else(|| Diagnostic::unsupported(self.name, WasmUnsupported::TooManyConstants))
    }

    #[inline]
    pub(super) fn scalar_constant(&mut self, value: WasmValue) -> Result<u32, Diagnostic> {
        self.append_constant(value.constant().ok_or_else(|| {
            Diagnostic::unsupported(
                self.name,
                WasmUnsupported::NonNullReferenceConstant,
            )
        })?)
    }

    #[inline]
    pub(super) fn load_scalar(
        &mut self,
        result: Register,
        value: WasmValue,
    ) -> Result<(), Diagnostic> {
        let constant = self.scalar_constant(value)?;
        self.emit_emission(wasm_emit::load_constant(result, constant))
    }

    /// Unpacks the results of a call whose results exceed the scalar arity from the bundle its
    /// `result` register holds into the `results` registers from `base`.
    pub(super) fn unpack_bundled_results(
        &mut self,
        base: Register,
        results: u16,
        result: Register,
    ) -> Result<(), Diagnostic> {
        if usize::from(results) > SCALAR_RETURN_ARITY {
            let bundle = self.push()?;
            self.emit_emission(wasm_emit::move_register(bundle, result))?;
            let index = self.push()?;
            for offset in 0..results {
                self.load_scalar(index, WasmValue::I32(i32::from(offset)))?;
                self.emit_emission(wasm_emit::get_index(base.offset(offset), bundle, index))?;
            }
            self.depth = base.raw() + results;
        }
        Ok(())
    }

    pub(super) fn emit_wasm_call(
        &mut self,
        params: u16,
        results: u16,
        target: WasmCallTarget,
        tail: bool,
    ) -> Result<(), Diagnostic> {
        let base = self.call_base(params)?;
        let immediate = ImmediateLayout::call_immediate(base, params, false, false);
        if ImmediateLayout::call_window_base(immediate) != base {
            return Err(Diagnostic::unsupported(
                self.name,
                WasmUnsupported::CallArgumentWindowOverflow,
            ));
        }
        let receiver = self.call_receiver(target)?;
        self.depth = base.raw();
        let result = self.push()?;
        let destination = if tail {
            Register::from_raw(result.raw() | crate::bytecode::RETURN_REGISTER)
        } else {
            result
        };
        let call = match target {
            WasmCallTarget::Known(function) => {
                wasm_emit::call_known(destination, function, immediate)
            }
            WasmCallTarget::Reference(reference) => {
                wasm_emit::call_through(destination, reference, receiver, immediate)
            }
        };
        self.emit_emission(call)?;
        if tail {
            self.make_dead();
            return Ok(());
        }
        self.depth = base.raw();
        self.push_call_results(base, results, result)
    }

    /// The base of a call's argument window: its `params` topmost operand positions, which must
    /// lie above the control's base.
    fn call_base(&self, params: u16) -> Result<Register, Diagnostic> {
        self.depth
            .checked_sub(params)
            .filter(|base| *base >= self.control_base().raw())
            .map(Register::from_raw)
            .ok_or_else(|| Diagnostic::unsupported(self.name, WasmUnsupported::CallArgumentStackUnderflow))
    }

    /// The receiver of a call: a reference target's closure, loaded with the void result, or
    /// zero for a known target.
    fn call_receiver(&mut self, target: WasmCallTarget) -> Result<Register, Diagnostic> {
        match target {
            WasmCallTarget::Known(_) => Ok(Register::from_raw(0)),
            WasmCallTarget::Reference(reference) => {
                self.depth = self.depth.max(reference.raw() + 1);
                let receiver = self.push()?;
                self.emit_emission(wasm_emit::load_constant(receiver, VOID_RESULT_CONSTANT))?;
                Ok(receiver)
            }
        }
    }

    /// Pushes a call's `results` from `base`, unpacked from the bundle its `result` holds when
    /// they exceed the scalar arity.
    fn push_call_results(
        &mut self,
        base: Register,
        results: u16,
        result: Register,
    ) -> Result<(), Diagnostic> {
        for _ in 0..results {
            self.push()?;
        }
        self.unpack_bundled_results(base, results, result)
    }
    /// A read or a write of a Wasm global that is held in the register `binding`.
    pub(super) fn global_register_access(
        &mut self,
        binding: Register,
        write: bool,
    ) -> Result<(), Diagnostic> {
        if write {
            let value = self.pop()?;
            return self.emit_emission(wasm_emit::global_set(value, binding));
        }
        let result = self.push()?;
        self.emit_emission(wasm_emit::global_get(result, binding))?;
        self.produced(result);
        Ok(())
    }

    /// A read or a write of a Wasm global, through its register or its instance.
    pub(super) fn global_get_or_set(
        &mut self,
        global_index: u32,
        write: bool,
    ) -> Result<(), Diagnostic> {
        let global = self
            .globals
            .get(global_index as usize)
            .ok_or_else(|| Diagnostic::unsupported(self.name, WasmUnsupported::GlobalOutOfBounds))?;
        if write && !global.mutable {
            return Err(Diagnostic::unsupported(
                self.name,
                WasmUnsupported::WriteImmutableGlobal,
            ));
        }
        if self.path == Reachability::Dead {
            return Ok(());
        }
        if let Some(value) = global.immutable_i32() {
            return self.push_alias(Alias::I32(value));
        }
        if let Some(binding) = self.global_register(global_index) {
            return self.global_register_access(binding, write);
        }
        let register = if write { self.pop()? } else { self.push()? };
        let depth = self.depth;
        // Keep the popped write operand live while loading the owner.
        if write {
            self.depth += 1;
        }
        let binding = self.instance_binding(global_index as usize)?;
        let emission = if write {
            wasm_emit::global_set(register, binding)
        } else {
            wasm_emit::global_get(register, binding)
        };
        self.emit_emission(emission)?;
        self.depth = depth;
        Ok(())
    }
}
