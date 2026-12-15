//! Function compiler core: instruction emission.

use super::*;
use crate::bytecode::{Emit, Pc};

/// The JS frontend states its instructions through the shared `Emit` constructors, so the
/// `Operations` combinators (`get_field`, `jump_if`) apply to it as they do to the Lua frontend.
impl Emit for FunctionCompiler<'_, '_> {
    #[inline]
    fn emit_op(&mut self, op: Op, a: Register, b: Register, c: Register, imm: u32) -> Pc {
        Pc::from(self.emit(op, a, b, c, imm))
    }
}

impl<'a, 'b> FunctionCompiler<'a, 'b> {
    /// A jump to the already-known pc `target`.
    pub(in crate::compile::ast) fn emit_jump_to(&mut self, target: u32) {
        self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            target,
        );
    }

    /// A jump whose target is patched later.
    pub(in crate::compile::ast) fn forward_jump(&mut self) -> usize {
        self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        )
    }

    pub(in crate::compile) fn clear_statement_completion(&mut self) {
        let target = match self.statement_completion {
            StatementCompletion::Track(target) => target,
            StatementCompletion::Finally { current, .. } => current,
            StatementCompletion::Ignored | StatementCompletion::Suppress(_) => return,
        };
        let undefined = self.literal(Constant::Undefined);
        self.emit(Op::Move, target, undefined, Register::from_raw(0), 0);
    }

    pub(super) fn record_statement_completion(&mut self, value: Register) {
        match self.statement_completion {
            StatementCompletion::Track(target) => {
                self.emit(Op::Move, target, value, Register::from_raw(0), 0);
            }
            StatementCompletion::Finally { current, .. } => {
                self.emit(Op::Move, current, value, Register::from_raw(0), 0);
            }
            StatementCompletion::Ignored | StatementCompletion::Suppress(_) => {}
        }
    }

    pub(in crate::compile) fn scoped_statements_without_completion(
        &mut self,
        body: &[Statement<'_>],
    ) {
        let previous = self.statement_completion;
        self.statement_completion = match previous {
            StatementCompletion::Track(register) | StatementCompletion::Suppress(register) => {
                StatementCompletion::Suppress(register)
            }
            StatementCompletion::Finally { current, .. } => StatementCompletion::Suppress(current),
            StatementCompletion::Ignored => StatementCompletion::Ignored,
        };
        self.scoped_statements(body);
        self.statement_completion = previous;
    }

    #[inline]
    pub(in crate::compile) fn emit(
        &mut self,
        op: Op,
        a: Register,
        b: Register,
        c: Register,
        imm: u32,
    ) -> usize {
        let c = self.owner.emitted_cache_site(op, b.raw(), c.raw(), imm);
        let instruction = Instr::try_new(op, a.raw(), b.raw(), c, imm)
            .unwrap_or_else(|| self.wide_instruction(op, a, b, c, imm));
        self.code.push(instruction);
        let at = self.code.len() - 1;
        self.record_source_position(op, at);
        self.record_emitted_sites(op, at, imm);
        at
    }

    /// The instruction for a field too wide to pack: a wide entry, or a `Nop` once the wide
    /// index is exhausted too.
    #[cold]
    pub(super) fn wide_instruction(
        &mut self,
        op: Op,
        a: Register,
        b: Register,
        c: u16,
        imm: u32,
    ) -> Instr {
        self.store_wide_instruction(WideInstruction::new(op, a.raw(), b.raw(), c, imm))
            .unwrap_or_else(|| {
                self.reject_packed_domain("wide instruction index exceeds its encoded domain");
                Instr::new(
                    Op::Nop,
                    0,
                    0,
                    0,
                    0,
                )
            })
    }

    /// Records the current source offset at `at`, unless the last entry already holds it.
    #[inline]
    pub(super) fn record_source_position(&mut self, op: Op, at: usize) {
        let Some(offset) = self.current_source_position else {
            return;
        };
        let repeats = self
            .source_positions
            .last()
            .is_some_and(|entry| entry.offset == offset);
        // Calls expose their own source position. An argument Move carrying
        // the same compressed position may disappear during rewriting.
        if repeats && op.control_flow_layout() != crate::bytecode::ControlFlowLayout::Call {
            return;
        }
        self.source_positions.push(crate::bytecode::SourceOffset {
            pc: u32::try_from(at).unwrap_or(u32::MAX),
            offset,
        });
    }

    /// Records the binding sites of the instruction `op` just emitted at `at`, which resolve
    /// names by the scope they run in.
    #[inline]
    pub(super) fn record_emitted_sites(&mut self, op: Op, at: usize, imm: u32) {
        if op == Op::MakeClosure && self.with_depth != self.modes.inherited_with_depth {
            self.record_lexical_binding_site(at);
        }
        // Deletion always resolves a binding by name, including block slots
        // whose storage atom differs from their source name.
        if op == Op::DeleteName
            || (self.with_depth != self.modes.inherited_with_depth
                && matches!(
                    op,
                    Op::LoadName
                        | Op::LoadNameCall
                        | Op::LoadNameTypeof
                        | Op::ResolveName
                        | Op::StoreName
                ))
        {
            self.record_name_binding_site(at, crate::bytecode::Atom::from_raw(imm));
        }
    }

    pub(in crate::compile) fn patch(&mut self, at: usize) {
        let target = self.code.len() as u32;
        self.patch_instruction(at, target);
    }

    pub(in crate::compile) fn patch_instruction(&mut self, at: usize, target: u32) {
        let instruction = self.code[at];
        if instruction.is_wide() {
            if let Some(wide) = self.wide.get_mut(instruction.wide_index()) {
                wide.set_jump_target(target);
            } else {
                self.reject_packed_domain("wide instruction target is missing");
            }
            return;
        }
        let mut patched = instruction;
        if patched.try_set_jump_target(target) {
            self.code[at] = patched;
        } else if let Some(wide) = self.store_wide_instruction({
            let mut wide = patched.as_wide();
            wide.set_jump_target(target);
            wide
        }) {
            self.code[at] = wide;
        } else {
            self.reject_packed_domain("jump target exceeds its encoded domain");
        }
    }

    pub(super) fn store_wide_instruction(&mut self, instruction: WideInstruction) -> Option<Instr> {
        let index = self.wide.len();
        self.wide.push(instruction);
        Instr::wide(index).or_else(|| {
            self.wide.pop();
            None
        })
    }

    pub(super) fn reject_packed_domain(&mut self, reason: &str) {
        if !self.pending.packed_domain_error {
            self.owner.reject(Span::default(), reason);
            self.pending.packed_domain_error = true;
        }
    }

    pub(in crate::compile) fn literal(&mut self, value: Constant) -> Register {
        let dst = self.reg();
        let id = self.owner.constant(value);
        self.emit(
            Op::LoadConst,
            dst,
            Register::from_raw(0),
            Register::from_raw(0),
            id,
        );
        dst
    }

    pub(in crate::compile) fn emit_hoisted(&mut self, body: &[Statement<'_>]) {
        for statement in body {
            let statement = super::super::early::statement_without_labels(statement);
            let Some((function, default_export)) = hoisted_function(statement) else {
                continue;
            };
            if function.body.is_none() || (function.id.is_none() && !default_export) {
                continue;
            }
            self.emit_hoisted_function(function, default_export);
        }
    }

    /// Initializes the module's default binding with the closure `dst` of the default-exported
    /// `function`, which is named by its own name or the module's default binding name.
    fn initialize_default_export(&mut self, function: &oxc_ast::ast::Function<'_>, dst: Register) {
        let binding = function
            .id
            .as_ref()
            .map(|identifier| identifier.name.to_string())
            .unwrap_or_else(|| super::super::module_default_binding(self.owner.source));
        let atom = self.owner.atom(&binding);
        self.store_atom_with_initialization(atom, dst, true);
    }

    /// Makes the closure of a hoisted function declaration and initializes its binding: the
    /// default export's, or the function's own name.
    fn emit_hoisted_function(
        &mut self,
        function: &oxc_ast::ast::Function<'_>,
        default_export: bool,
    ) {
        let context = super::super::replay::PlainFunctionContext {
            expression: false,
            default_export,
            scopes: self.capture_scopes(),
            parent: self.function_id,
            with_depth: self.with_depth,
            inherited_strict: self.strict,
            prototype_unobservable: false,
        };
        let id = self.owner.compile_plain_function(function, context);
        let dst = self.reg();
        self.emit(
            Op::MakeClosure,
            dst,
            Register::from_raw(0),
            Register::from_raw(0),
            id,
        );
        if default_export {
            self.initialize_default_export(function, dst);
        } else if let Some(identifier) = &function.id {
            self.initialize_hoisted_name(identifier.name.as_str(), dst);
        }
        self.release_temporaries();
    }

    /// Initializes the binding `name` of a hoisted function declaration to the closure in `dst`. In
    /// an eval's top-level function, a var-scoped name stores through its variable binding.
    fn initialize_hoisted_name(&mut self, name: &str, dst: Register) {
        let atom = self.owner.atom(name);
        if self.function_id == 0
            && self.owner.eval_context.is_some()
            && self.active_lexical_binding(atom).is_none()
            && let Some(slot) = self.regs.local_slots.get(&atom).copied()
        {
            self.emit(
                Op::StoreVarBinding,
                dst,
                Register::from_raw(0),
                Register::from_raw(0),
                u32::from(slot),
            );
        } else {
            self.initialize_atom(atom, dst);
        }
    }
}

/// The function a statement hoists, and whether it is a default export's (`export default
/// function`).
fn hoisted_function<'s, 'a>(
    statement: &'s Statement<'a>,
) -> Option<(&'s oxc_ast::ast::Function<'a>, bool)> {
    match statement {
        Statement::FunctionDeclaration(function) => Some((&**function, false)),
        Statement::ExportDeclaration(export) => match &export.declaration {
            oxc_ast::ast::Declaration::FunctionDeclaration(function) => Some((&**function, false)),
            _ => None,
        },
        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
            oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                Some((&**function, true))
            }
            _ => None,
        },
        _ => None,
    }
}
