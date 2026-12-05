//! Array lowering: element access, constructors, segment initializers, bulk fill and copy, and
//! length. Each operator checks its declaration first, then emits when the code is reachable.

use super::*;
use crate::staged::wasm_gc::ArrayConstruction;

/// The kind, whether it constructs, the array type and the segment of a segment initializer.
fn segment_initializer(operator: &Operator<'_>) -> Option<(ArraySegmentKind, bool, u32, u32)> {
    match *operator {
        Operator::ArrayNewData {
            array_type_index,
            array_data_index,
        } => Some((
            ArraySegmentKind::Data,
            true,
            array_type_index,
            array_data_index,
        )),
        Operator::ArrayNewElem {
            array_type_index,
            array_elem_index,
        } => Some((
            ArraySegmentKind::Element,
            true,
            array_type_index,
            array_elem_index,
        )),
        Operator::ArrayInitData {
            array_type_index,
            array_data_index,
        } => Some((
            ArraySegmentKind::Data,
            false,
            array_type_index,
            array_data_index,
        )),
        Operator::ArrayInitElem {
            array_type_index,
            array_elem_index,
        } => Some((
            ArraySegmentKind::Element,
            false,
            array_type_index,
            array_elem_index,
        )),
        _ => None,
    }
}

impl Lowering<'_> {
    /// `array.get`, `array.get_s`, `array.get_u` and `array.set`.
    pub(super) fn array_element(
        &mut self,
        access: GcFieldAccess,
        index: u32,
    ) -> Result<(), Diagnostic> {
        let field = self
            .signatures
            .declarations
            .array_field(index)
            .filter(|field| access.supports(*field))
            .ok_or_else(|| {
                Diagnostic::unsupported(self.name, "invalid Wasm array element access")
            })?;
        if let StorageType::Val(ty) = field.element_type
            && self
                .signatures
                .declarations
                .callable_value_type(ty)
                .is_none()
        {
            return Err(Diagnostic::unsupported(
                self.name,
                "unsupported Wasm array element",
            ));
        }
        if self.path == Reachability::Live {
            self.emit_array_element(access, field.element_type)?;
        }
        Ok(())
    }

    /// Emits a live array element access of `element_type` (`array_element`'s rows).
    fn emit_array_element(
        &mut self,
        access: GcFieldAccess,
        element_type: StorageType,
    ) -> Result<(), Diagnostic> {
        let value = if access == GcFieldAccess::Write {
            Some(self.pop()?)
        } else {
            None
        };
        let element = self.pop()?;
        let reference = self.pop()?;
        let (a, b, c) = match value {
            Some(value) => (reference, element, value),
            None => (self.push()?, reference, element),
        };
        self.emit(
            GcStep::field_step(Aggregate::Array, access).op(),
            a,
            b,
            c,
            GcField::new(0, element_type).expect("index 0 fits").tag(),
        )
    }

    /// The array segment initializers, which copy from the module's data or element segments.
    pub(super) fn array_segment_operator(
        &mut self,
        operator: &Operator<'_>,
    ) -> Result<bool, Diagnostic> {
        let Some((kind, construct, index, segment)) = segment_initializer(operator) else {
            return Ok(false);
        };
        self.array_segment(kind, construct, index, segment)?;
        Ok(true)
    }

    /// The array fill, copy, constructor and length operators.
    pub(super) fn array_value_operator(
        &mut self,
        operator: &Operator<'_>,
    ) -> Result<bool, Diagnostic> {
        let result = match *operator {
            Operator::ArrayFill { array_type_index } => self.array_bulk(array_type_index, None),
            Operator::ArrayCopy {
                array_type_index_dst,
                array_type_index_src,
            } => self.array_bulk(array_type_index_dst, Some(array_type_index_src)),
            Operator::ArrayNew { array_type_index } => {
                self.array_constructor(ArrayConstruction::Repeated, array_type_index, None)
            }
            Operator::ArrayNewDefault { array_type_index } => {
                self.array_constructor(ArrayConstruction::Default, array_type_index, None)
            }
            Operator::ArrayNewFixed {
                array_type_index,
                array_size,
            } => {
                self.array_constructor(ArrayConstruction::Fixed, array_type_index, Some(array_size))
            }
            Operator::ArrayLen => self.array_len(),
            _ => return Ok(false),
        };
        result.map(|()| true)
    }

    /// Every array operator other than element access: segments, values, and length.
    pub(super) fn array_operator(&mut self, operator: &Operator<'_>) -> Result<bool, Diagnostic> {
        Ok(self.array_segment_operator(operator)? || self.array_value_operator(operator)?)
    }

    fn array_len(&mut self) -> Result<(), Diagnostic> {
        if self.path == Reachability::Live {
            let input = self.pop()?;
            let result = self.push()?;
            self.emit(GcStep::ArrayLen.op(), result, input, 0, 0)?;
        }
        Ok(())
    }

    fn check_array_constructor(
        &self,
        construction: ArrayConstruction,
        index: u32,
    ) -> Result<(), Diagnostic> {
        let field = self
            .signatures
            .declarations
            .array_field(index)
            .ok_or_else(|| {
                Diagnostic::unsupported(self.name, "unsupported Wasm array declaration")
            })?;
        if let StorageType::Val(ty) = field.element_type
            && (self
                .signatures
                .declarations
                .callable_value_type(ty)
                .is_none()
                || construction == ArrayConstruction::Default && !ty.is_defaultable())
        {
            return Err(Diagnostic::unsupported(
                self.name,
                "unsupported Wasm array element",
            ));
        }
        Ok(())
    }

    /// The operand window of a constructor: its base register and its operand count. A fixed
    /// constructor's elements are the top `count` registers, which its result then replaces.
    fn constructor_window(
        &mut self,
        construction: ArrayConstruction,
        fixed: Option<u32>,
    ) -> Result<(Register, Register), Diagnostic> {
        match fixed {
            Some(count) => {
                let count = u16::try_from(count).map_err(|_| {
                    Diagnostic::unsupported(
                        self.name,
                        "Wasm fixed array window exceeds register layout",
                    )
                })?;
                let base = self
                    .depth
                    .checked_sub(count)
                    .filter(|&base| base >= self.control_base())
                    .ok_or_else(|| {
                        Diagnostic::unsupported(self.name, "missing Wasm fixed array elements")
                    })?;
                self.depth = base;
                Ok((base, count))
            }
            None => {
                let count = self.pop()?;
                if construction == ArrayConstruction::Repeated {
                    Ok((self.pop()?, count))
                } else {
                    Ok((count, 0))
                }
            }
        }
    }

    fn array_constructor(
        &mut self,
        construction: ArrayConstruction,
        index: u32,
        fixed: Option<u32>,
    ) -> Result<(), Diagnostic> {
        self.check_array_constructor(construction, index)?;
        if self.path == Reachability::Live {
            let (base, extra) = self.constructor_window(construction, fixed)?;
            let result = self.push()?;
            self.emit(
                GcStep::ArrayNew { construction }.op(),
                result,
                base,
                extra,
                index,
            )?;
        }
        Ok(())
    }

    fn segment_slot(
        &self,
        kind: ArraySegmentKind,
        element_type: StorageType,
        segment: u32,
    ) -> Result<u16, Diagnostic> {
        match kind {
            ArraySegmentKind::Data => self.data_slot(segment),
            ArraySegmentKind::Element => {
                let slot = self.element_slot(segment)?;
                let StorageType::Val(wasmparser::ValType::Ref(target)) = element_type else {
                    unreachable!("reference storage")
                };
                if !self.signatures.declarations.reference_subtype(
                    self.elements[segment as usize].element_type,
                    &self.signatures.declarations,
                    target,
                ) {
                    return Err(Diagnostic::unsupported(
                        self.name,
                        "incompatible Wasm array element segment",
                    ));
                }
                Ok(slot)
            }
        }
    }

    fn array_segment(
        &mut self,
        kind: ArraySegmentKind,
        construct: bool,
        index: u32,
        segment: u32,
    ) -> Result<(), Diagnostic> {
        let field = self
            .signatures
            .declarations
            .array_field(index)
            .filter(|field| (construct || field.mutable) && kind.accepts(field.element_type))
            .ok_or_else(|| {
                Diagnostic::unsupported(self.name, "invalid Wasm array segment storage")
            })?;
        let slot = self.segment_slot(kind, field.element_type, segment)?;
        if self.path == Reachability::Live {
            self.emit_array_segment(kind, construct, index, slot)?;
        }
        Ok(())
    }

    /// Emits a live segment initializer: `array.new_data` and `array.new_elem` build a new array
    /// from the segment, the `init` forms copy it into an existing one.
    fn emit_array_segment(
        &mut self,
        kind: ArraySegmentKind,
        construct: bool,
        index: u32,
        slot: u16,
    ) -> Result<(), Diagnostic> {
        let count = self.pop()?;
        let input = self.pop()?;
        if construct {
            self.emit_array_new_segment(kind, index, slot, count, input)
        } else {
            self.emit_array_init_segment(kind, slot, count, input)
        }
    }

    /// `array.new_data` and `array.new_elem`: the offset and count are the stack slots below the
    /// result, and the segment binding is appended after them.
    fn emit_array_new_segment(
        &mut self,
        kind: ArraySegmentKind,
        index: u32,
        slot: u16,
        count: Register,
        input: Register,
    ) -> Result<(), Diagnostic> {
        self.depth = count + 1;
        self.instance_binding(usize::from(slot))?;
        self.depth = input;
        let result = self.push()?;
        self.emit(
            GcStep::ArraySegment { kind, init: false }.op(),
            result,
            input,
            ArraySegmentInput::COUNT,
            index,
        )
    }

    /// `array.init_data` and `array.init_elem`: the segment is copied into the array below it.
    fn emit_array_init_segment(
        &mut self,
        kind: ArraySegmentKind,
        slot: u16,
        count: Register,
        input: Register,
    ) -> Result<(), Diagnostic> {
        let output = self.pop()?;
        let array = self.pop()?;
        let depth = self.depth;
        self.depth = count + 1;
        let segment = self.instance_binding(usize::from(slot))?;
        self.emit(
            GcStep::ArraySegment { kind, init: true }.op(),
            array,
            segment,
            count,
            crate::bytecode::ImmediateLayout::register_pair_immediate(output, input),
        )?;
        self.depth = depth;
        Ok(())
    }

    fn check_array_bulk(&self, destination: u32, source: Option<u32>) -> Result<(), Diagnostic> {
        let owner = &self.signatures.declarations;
        let destination = owner
            .array_field(destination)
            .filter(|field| field.mutable)
            .ok_or_else(|| {
                Diagnostic::unsupported(self.name, "invalid Wasm array bulk destination")
            })?;
        if let Some(source) = source {
            let source = owner.array_field(source).ok_or_else(|| {
                Diagnostic::unsupported(self.name, "invalid Wasm array bulk source")
            })?;
            if !storage_subtype(source.element_type, owner, destination.element_type, owner) {
                return Err(Diagnostic::unsupported(
                    self.name,
                    "incompatible Wasm array copy storage",
                ));
            }
        } else if let StorageType::Val(ty) = destination.element_type
            && owner.callable_value_type(ty).is_none()
        {
            return Err(Diagnostic::unsupported(
                self.name,
                "unsupported Wasm array fill storage",
            ));
        }
        Ok(())
    }

    /// Emits a live `array.copy` (`has_source`) or `array.fill` from the operands on the stack.
    fn emit_array_bulk(&mut self, has_source: bool) -> Result<(), Diagnostic> {
        let count = self.pop()?;
        let (input, source_value) = if has_source {
            let input = self.pop()?;
            (Some(input), self.pop()?)
        } else {
            (None, self.pop()?)
        };
        let output = self.pop()?;
        let destination = self.pop()?;
        self.emit(
            if has_source {
                GcStep::ArrayCopy.op()
            } else {
                GcStep::ArrayFill.op()
            },
            destination,
            source_value,
            count,
            crate::bytecode::ImmediateLayout::register_pair_immediate(
                output,
                input.unwrap_or(output),
            ),
        )
    }

    fn array_bulk(&mut self, destination: u32, source: Option<u32>) -> Result<(), Diagnostic> {
        self.check_array_bulk(destination, source)?;
        if self.path == Reachability::Live {
            self.emit_array_bulk(source.is_some())?;
        }
        Ok(())
    }
}
