//! Exception lowering: try regions, legacy try/catch/delegate, throws and the values a catch
//! binds. Handlers are recorded against the lexical region they protect.

use crate::wasm::unsupported::WasmUnsupported;
use super::*;

impl Lowering<'_> {
    /// Tag indices are validated by the decode-time validator.
    fn tag_params(&self, index: u32) -> Result<u16, Diagnostic> {
        let tag = &self.tags[index as usize];
        let ty = self
            .signatures
            .declarations
            .function(self.name, tag.ty as usize)?;
        u16::try_from(ty.params().len())
            .map_err(|_| self.control_error(WasmUnsupported::TooManyExceptionValues))
    }

    /// The payload type of each of tag `index`'s params, in order; a vector param is unsupported.
    fn tag_payload_types(
        &self,
        index: u32,
    ) -> Result<Vec<crate::staged::wasm_exception::PayloadType>, Diagnostic> {
        let tag = &self.tags[index as usize];
        let ty = self
            .signatures
            .declarations
            .function(self.name, tag.ty as usize)?;
        ty.params()
            .iter()
            .map(|param| {
                self.signatures
                    .declarations
                    .callable_value_type(*param)
                    .and_then(crate::staged::wasm_exception::PayloadType::of)
                    .ok_or_else(|| self.control_error(WasmUnsupported::UnsupportedExceptionValueType))
            })
            .collect()
    }

    fn tag_binding(&mut self, index: u32) -> Result<Register, Diagnostic> {
        self.tag_params(index)?;
        self.instance_binding(
            self.globals.len()
                + self.memories.len()
                + self.data.len()
                + self.tables.len()
                + self.elements.len()
                + index as usize,
        )
    }

    /// Catch labels and their arities are validated by the decode-time validator; only the
    /// representable exception value counts are checked here.
    pub(super) fn begin_try(&mut self, table: &TryTable) -> Result<(), Diagnostic> {
        for &catch in &table.catches {
            let (tag, _, reference) = catch_parts(catch);
            let params = tag
                .map(|tag| self.tag_params(tag))
                .transpose()?
                .unwrap_or(0);
            params
                .checked_add(u16::from(reference))
                .ok_or_else(|| self.control_error(WasmUnsupported::TooManyCatchValues))?;
        }
        if table.catches.is_empty() || self.path == Reachability::Dead {
            return self.begin(Kind::Block, table.ty);
        }
        let slot = self.exception_slot()?;
        self.begin(
            Kind::Try(TryRegion {
                start: self.code.len(),
                slot,
                catches: table.catches.clone(),
            }),
            table.ty,
        )
    }

    pub(super) fn exception_slot(&mut self) -> Result<u16, Diagnostic> {
        let slot = self
            .temporary_base
            .checked_add(self.temporary_locals)
            .ok_or_else(|| self.control_error(WasmUnsupported::TooManyExceptionLocals))?;
        self.temporary_locals = self
            .temporary_locals
            .checked_add(1)
            .filter(|temporary| self.temporary_base.checked_add(*temporary).is_some())
            .ok_or_else(|| self.control_error(WasmUnsupported::TooManyExceptionLocals))?;
        Ok(slot)
    }

    /// The decode-time validator rejects a `catch` outside a legacy try body or catch arm.
    pub(super) fn legacy_catch(&mut self, tag: Option<u32>) -> Result<(), Diagnostic> {
        let control = self.controls.last().expect("validated: catch inside a try");
        let Kind::LegacyTry(region) = &control.kind else {
            unreachable!("validated: catch inside a legacy try")
        };
        let (base, slot, entered) = (control.base, region.slot, control.entered);
        let (body, next) = match region.arm {
            LegacyArm::Body { start } => (Some(start), None),
            LegacyArm::Catch { next: Some(next) } => (None, Some(next)),
            LegacyArm::Catch { next: None } => unreachable!("validated: no catch after catch_all"),
        };
        self.finish_delegation(self.controls.len() - 1)?;
        let end = self.code.len();
        if self.path == Reachability::Live {
            let exit = self.jump()?;
            self.controls.last_mut().unwrap().exits.push(exit);
        }
        let target = self.code.len();
        if let Some(next) = next {
            self.patch_jump(next, target)?;
        }
        if let Some(start) = body {
            self.protect_exception_region(start, end, target, slot)?;
        }
        let next = self.catch_values(slot, base, tag, false)?;
        self.controls.last_mut().unwrap().kind = Kind::LegacyTry(LegacyTry {
            slot,
            arm: LegacyArm::Catch { next },
        });
        self.path = entered;
        Ok(())
    }

    /// The decode-time validator checks that the rethrow label names a catch.
    pub(super) fn legacy_rethrow(&mut self, depth: u32) -> Result<(), Diagnostic> {
        let index = self
            .controls
            .len()
            .checked_sub(depth as usize + 1)
            .expect("validated: rethrow label");
        let Kind::LegacyTry(LegacyTry {
            slot,
            arm: LegacyArm::Catch { .. },
        }) = self.controls[index].kind
        else {
            unreachable!("validated: rethrow label is a catch")
        };
        if self.path == Reachability::Live {
            let exception = self.push()?;
            self.emit_emission(wasm_emit::load_local(exception, slot))?;
            self.emit_emission(wasm_emit::throw_ref(exception))?;
            self.make_dead();
        }
        Ok(())
    }

    /// The decode-time validator checks that `delegate` closes a try body and its label.
    pub(super) fn legacy_delegate(&mut self, depth: u32) -> Result<(), Diagnostic> {
        let current = self
            .controls
            .len()
            .checked_sub(1)
            .expect("validated: delegate in a try");
        let destination = current
            .checked_sub(depth as usize + 1)
            .expect("validated: delegate label");
        let Kind::LegacyTry(LegacyTry {
            arm: LegacyArm::Body { start },
            ..
        }) = self.controls[current].kind
        else {
            unreachable!("validated: delegate closes a try body")
        };
        // Delegations targeting this try must remain inside its outgoing region.
        self.finish_delegation(current)?;
        let end = self.code.len();
        if start != end {
            self.delegate_region(current, destination, start, end)?;
        }
        self.end()
    }

    /// The exception region `start..end` of try body `current` delegates its exceptions to
    /// `destination`, whose delegation pad rethrows them.
    fn delegate_region(
        &mut self,
        current: usize,
        destination: usize,
        start: usize,
        end: usize,
    ) -> Result<(), Diagnostic> {
        let slot = self.delegation_slot(destination)?;
        if self.path == Reachability::Live {
            let exit = self.jump()?;
            self.controls[current].exits.push(exit);
        }
        let target = self.code.len();
        let jump = self.jump()?;
        self.controls[destination]
            .delegation
            .as_mut()
            .unwrap()
            .jumps
            .push(jump);
        self.protect_exception_region(start, end, target, slot)
    }

    /// The slot holding `destination`'s delegated exception, allocated on first use.
    fn delegation_slot(&mut self, destination: usize) -> Result<u16, Diagnostic> {
        match &self.controls[destination].delegation {
            Some(delegation) => Ok(delegation.slot),
            None => {
                let slot = self.exception_slot()?;
                self.controls[destination].delegation = Some(Delegation {
                    slot,
                    jumps: vec![],
                });
                Ok(slot)
            }
        }
    }

    pub(super) fn finish_delegation(&mut self, destination: usize) -> Result<(), Diagnostic> {
        let (slot, jumps) = match self.controls[destination].delegation.as_mut() {
            Some(delegation) if !delegation.jumps.is_empty() => {
                (delegation.slot, std::mem::take(&mut delegation.jumps))
            }
            _ => return Ok(()),
        };
        // Normal completion bypasses the exceptional continuation. Placement at
        // the destination boundary skips closed inner handlers, while preserving
        // its own enclosing handler (or propagating outside a catch/function).
        if self.path == Reachability::Live {
            let exit = self.jump()?;
            self.controls[destination].exits.push(exit);
        }
        let target = self.code.len();
        for jump in jumps {
            self.patch_jump(jump, target)?;
        }
        let depth = self.depth;
        let exception = self.push()?;
        self.emit_emission(wasm_emit::load_local(exception, slot))?;
        self.emit_emission(wasm_emit::throw_ref(exception))?;
        self.depth = depth;
        Ok(())
    }

    pub(super) fn finish_legacy_try(
        &mut self,
        region: &LegacyTry,
        base: Register,
    ) -> Result<(), Diagnostic> {
        let LegacyArm::Catch { next: Some(next) } = region.arm else {
            return Ok(());
        };
        let normal = if self.path == Reachability::Live {
            Some(self.jump()?)
        } else {
            None
        };
        self.patch_jump(next, self.code.len())?;
        self.depth = base.raw();
        let exception = self.push()?;
        self.emit_emission(wasm_emit::load_local(exception, region.slot))?;
        self.emit_emission(wasm_emit::throw_ref(exception))?;
        if let Some(normal) = normal {
            self.patch_jump(normal, self.code.len())?;
        }
        Ok(())
    }

    pub(super) fn throw_tag(&mut self, index: u32) -> Result<(), Diagnostic> {
        let params = self.tag_params(index)?;
        if self.path == Reachability::Dead {
            return Ok(());
        }
        let base = self
            .depth
            .checked_sub(params)
            .filter(|base| *base >= self.control_base().raw())
            .map(Register::from_raw)
            .ok_or_else(|| self.control_error(WasmUnsupported::MissingExceptionValues))?;
        let count = params
            .checked_add(super::super::tag::ExceptionInput::MIN_COUNT)
            .ok_or_else(|| self.control_error(WasmUnsupported::TooManyExceptionValues))?;
        self.push()?;
        // Shift upward in reverse before inserting the tag at the window's head.
        for offset in (0..params).rev() {
            self.emit_emission(wasm_emit::move_register(
                base.offset(offset + super::super::tag::ExceptionInput::Payload as u16),
                base.offset(offset),
            ))?;
        }
        let tag = self.tag_binding(index)?;
        self.emit_emission(wasm_emit::move_register(
            base.offset(super::super::tag::ExceptionInput::Tag as u16),
            tag,
        ))?;
        self.emit_emission(wasm_emit::exception_new(base, count))?;
        self.emit_emission(wasm_emit::throw_ref(base))?;
        self.make_dead();
        Ok(())
    }

    pub(super) fn finish_try(
        &mut self,
        region: &TryRegion,
        base: Register,
    ) -> Result<(), Diagnostic> {
        let end = self.code.len();
        if region.start == end {
            return Ok(());
        }
        let normal = if self.path == Reachability::Live {
            Some(self.jump()?)
        } else {
            None
        };
        let target = self.code.len();
        for &catch in &region.catches {
            let (tag, label, reference) = catch_parts(catch);
            let next = self.catch_values(region.slot, base, tag, reference)?;
            self.branch(label)?;
            if let Some(next) = next {
                self.patch_jump(next, self.code.len())?;
            }
        }
        self.depth = base.raw();
        let exception = self.push()?;
        self.emit_emission(wasm_emit::load_local(exception, region.slot))?;
        self.emit_emission(wasm_emit::throw_ref(exception))?;
        if let Some(normal) = normal {
            self.patch_jump(normal, self.code.len())?;
        }
        self.protect_exception_region(region.start, end, target, region.slot)
    }

    fn catch_values(
        &mut self,
        slot: u16,
        base: Register,
        tag: Option<u32>,
        reference: bool,
    ) -> Result<Option<usize>, Diagnostic> {
        let params = tag
            .map(|tag| self.tag_params(tag))
            .transpose()?
            .unwrap_or(0);
        let count = params
            .checked_add(u16::from(reference))
            .ok_or_else(|| self.control_error(WasmUnsupported::TooManyCatchValues))?;
        self.depth = base
            .raw()
            .checked_add(count)
            .ok_or_else(|| self.control_error(WasmUnsupported::TooManyCatchRegisters))?;
        let exception = self.push()?;
        self.emit_emission(wasm_emit::load_local(exception, slot))?;
        let next = tag
            .map(|tag| self.match_catch_tag(exception, tag))
            .transpose()?;
        self.load_payloads(tag, base, params, exception)?;
        if reference {
            self.emit_emission(wasm_emit::move_register(base.offset(params), exception))?;
        }
        self.depth = base.raw() + count;
        Ok(next)
    }

    /// The jump taken when the caught exception is not an instance of `tag`.
    fn match_catch_tag(&mut self, exception: Register, tag: u32) -> Result<usize, Diagnostic> {
        let tag = self.tag_binding(tag)?;
        let condition = self.push()?;
        self.emit_emission(wasm_emit::exception_match(condition, exception, tag))?;
        self.jump_on(Condition::Value(condition), false)
    }

    /// Loads the payload values of a caught `tag` from the exception into the catch registers.
    fn load_payloads(
        &mut self,
        tag: Option<u32>,
        base: Register,
        params: u16,
        exception: Register,
    ) -> Result<(), Diagnostic> {
        let types = tag
            .map(|tag| self.tag_payload_types(tag))
            .transpose()?
            .unwrap_or_default();
        for (offset, ty) in (0..params).zip(types) {
            self.emit_emission(wasm_emit::exception_payload(
                base.offset(offset),
                exception,
                offset,
                ty,
            ))?;
        }
        Ok(())
    }

    fn protect_exception_region(
        &mut self,
        start: usize,
        end: usize,
        target: usize,
        slot: u16,
    ) -> Result<(), Diagnostic> {
        if start == end {
            return Ok(());
        }
        self.handlers.push(crate::bytecode::Handler {
            start: u32::try_from(start)
                .map_err(|_| self.control_error(WasmUnsupported::HandlerStartOutOfBounds))?,
            end: u32::try_from(end)
                .map_err(|_| self.control_error(WasmUnsupported::HandlerEndOutOfBounds))?,
            target: u32::try_from(target)
                .map_err(|_| self.control_error(WasmUnsupported::HandlerTargetOutOfBounds))?,
            slot: Some(crate::bytecode::ThrownValueSlot::Local(slot)),
            return_target: None,
            return_slot: None,
            with_depth: 0,
        });
        Ok(())
    }

    #[inline]
    pub(super) fn control_error(&self, message: WasmUnsupported) -> Diagnostic {
        Diagnostic::unsupported(self.name, message)
    }
}
