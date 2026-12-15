//! The Wasm tier's control flow: branches, tables, traps and returns built from the `Leave` of
//! a `Flow` step (`staged::wasm_flow`), the select as the stage's primitive, and the analysis
//! of each step's operands.

use super::wasm_instance_stage::value_kind;
use super::{Analysis, AnalysisState, Emitter, Kind, Slot, eager_unreachable_admitted};
use quench_emit::codegen::ir;
use quench_runtime::WasmType;
use quench_runtime::bytecode::{Function, WideInstruction};
use quench_runtime::staged::machine::MachineStage;
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_flow::{Flow, Leave};
use quench_runtime::staged::wasm_instance_rules as rules;
use std::ops::RangeInclusive;
use quench_runtime::bytecode::Register;

impl Emitter<'_, '_> {
    /// Lowers a flow step; whether control continues to the next instruction.
    pub fn flow(
        &mut self,
        function: &Function,
        pc: usize,
        instruction: WideInstruction,
        flow: Flow,
    ) -> bool {
        if flow == Flow::Select {
            self.select_register(pc, instruction);
        }
        match flow.leave(pc, instruction) {
            Leave::Next => return true,
            Leave::Jump(target) => self.jump(target, self.polls(pc, target)),
            Leave::Table(entries) => self.branch_table(function, pc, instruction.register_a(), entries),
            Leave::Trap(trap) => {
                let block = self.machine().trap_block(trap);
                rules::goto(self.machine(), block, &[]);
            }
            Leave::Return => self.return_register(instruction.register_a()),
        }
        false
    }

    fn select_register(&mut self, pc: usize, instruction: WideInstruction) {
        let (condition, _) = instruction.register_pair();
        let kind = self.operand_kind(pc);
        let condition = self.read(condition, Kind::I32);
        let taken = self.read(instruction.register_b(), kind);
        let other = self.read(instruction.register_c(), kind);
        let value = MachineStage::select(self.machine(), condition, taken, other);
        self.write(instruction.register_a(), kind, value);
    }

    /// A branch table on the i32 `selector`, a loop that repeats through the table alone
    /// polling like a jump.
    fn branch_table(
        &mut self,
        function: &Function,
        pc: usize,
        selector: Register,
        entries: RangeInclusive<usize>,
    ) {
        let targets: Vec<usize> = entries
            .map(|entry| function.widened(function.code[entry]).jump_target() as usize)
            .collect();
        let selector = self.read(selector, Kind::I32);
        if targets.iter().any(|&target| target <= pc) {
            self.interrupt_safepoint();
        }
        let (default, cases) = targets.split_last().expect("a default entry");
        let default = self.block(*default);
        let default = self.body.core.builder.block_call(default, &[]);
        let cases: Vec<_> = cases
            .iter()
            .map(|target| {
                let block = self.block(*target);
                self.body.core.builder.block_call(block, &[])
            })
            .collect();
        let table = ir::JumpTableData::new(default, &cases);
        let table = self.body.core.builder.create_jump_table(table);
        rules::dispatch(self.machine(), selector, table);
    }

    /// Returns the function's result, read from `register`, with the success status.
    pub fn return_register(&mut self, register: Register) {
        let status = self.constant(Width::I64, 0);
        let mut values = vec![status];
        if let Some(ty) = self.plan.result {
            values.push(self.read(register, Kind::of(ty).expect("planned")));
        }
        rules::leave(self.machine(), &values);
    }
}

impl Analysis<'_> {
    /// Checks a flow step's operands and applies its register writes. `result` is the type the
    /// function returns.
    pub fn transfer_flow(
        &self,
        function: &Function,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        flow: Flow,
        result: Option<WasmType>,
    ) -> Option<()> {
        let registers = function.registers;
        let kind = |register: Register| value_kind(state.get(register, registers)?);
        match flow {
            Flow::Jump => Some(()),
            // Entries are `Jump`s; validation guarantees it for reachable tables.
            Flow::Table => (kind(instruction.register_a())? == Kind::I32).then_some(()),
            Flow::Select => {
                let (condition, _) = instruction.register_pair();
                (kind(condition)? == Kind::I32).then_some(())?;
                let selected = kind(instruction.register_b())?;
                (kind(instruction.register_c())? == selected).then_some(())?;
                state.set(instruction.register_a(), registers, Slot::Value(selected))
            }
            Flow::Unreachable => {
                (self.experimental_root_compilation || eager_unreachable_admitted()).then_some(())
            }
            Flow::Return => match result {
                Some(ty) => (kind(instruction.register_a())? == Kind::of(ty)?).then_some(()),
                None => Some(()),
            },
        }
    }
}
