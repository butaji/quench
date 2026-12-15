//! The one Cranelift function builder of the Quench runtime, opaque outside this crate. Tiers build
//! instructions only through the machine traits (`crate::machine`), which are written over the
//! builder's private `ins()`; the methods here are the function's plumbing: its blocks, variables,
//! stack slots, signatures and references, and a read-only view of its IR.

use crate::regions;
use cranelift_codegen::ir::{
    self, AliasRegion, AliasRegionData, Block, ExtFuncData, FuncRef, GlobalValue, GlobalValueData,
    Inst, JumpTable, JumpTableData, MemFlagsData, SigRef, StackSlot, StackSlotData, Type, Value,
};
use cranelift_codegen::ir::InstBuilder;
use cranelift_codegen::isa::CallConv;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use quench_runtime::WasmTrap;
use quench_runtime::staged::region::Access;
use quench_runtime::wasm::trap::COMPILED_TRAPS;

/// The exception payloads a `try_call`'s handler takes as its block arguments, in order (`BlockArg::TryCallExn`): the
/// thrown word, then its kind. Cranelift's exception ABI passes them in the first two payload registers (`rax`, `rdx`
/// on x86-64; `x0`, `x1` on AArch64), so a handler reads both where the unwinder resumes it.
pub const EXCEPTION_PAYLOADS: [u32; 2] = [0, 1];

/// A Cranelift function under construction. The fields are private: nothing outside this crate
/// reaches the instruction builder, only the methods below and the machine traits.
pub struct Builder<'b> {
    builder: FunctionBuilder<'b>,
    /// The convention callouts (`call_words`, `call_lanes`) take when the function's own is not
    /// theirs: a Wasm body runs under `Tail`, whose callouts carry the ISA's default. `None` takes
    /// the function's own.
    callout: Option<CallConv>,
    /// The block each compiled trap jumps to, by its status (`trap_block`): one per trap, shared by every check.
    trap_blocks: [Option<Block>; COMPILED_TRAPS.len()],
}

impl<'b> Builder<'b> {
    /// A builder of `function`, whose SSA tables are `context` (reused across lowerings).
    pub fn new(function: &'b mut ir::Function, context: &'b mut FunctionBuilderContext) -> Self {
        Self {
            builder: FunctionBuilder::new(function, context),
            callout: None,
            trap_blocks: [None; COMPILED_TRAPS.len()],
        }
    }

    /// Sets the convention of the callouts the function makes (`call_words`, `call_lanes`).
    pub fn set_callout_call_conv(&mut self, call_conv: CallConv) {
        self.callout = Some(call_conv);
    }

    /// The convention a callout runs under: the one set, else the function's own (which a `Tail`
    /// body never has).
    pub(crate) fn callout_call_conv(&self) -> CallConv {
        if let Some(call_conv) = self.callout {
            return call_conv;
        }
        let own = self.builder.func.signature.call_conv;
        debug_assert_ne!(
            own,
            CallConv::Tail,
            "a Tail body names its callout convention"
        );
        own
    }

    /// The instruction builder, for the machine's own impls in this crate.
    pub(crate) fn function_builder(&mut self) -> &mut FunctionBuilder<'b> {
        &mut self.builder
    }

    /// The function's reference to `signature`: the one it imported already, or a new import. Cranelift
    /// keeps one `SigRef` per imported signature and lowers each one's ABI, so the call sites of one shape
    /// share a reference instead of importing the signature again each.
    pub(crate) fn signature_ref(&mut self, signature: ir::Signature) -> SigRef {
        let func = &mut self.builder.func;
        match func.dfg.signatures.iter().find(|(_, imported)| **imported == signature) {
            Some((reference, _)) => reference,
            None => func.import_signature(signature),
        }
    }

    /// The function under construction, read only.
    pub fn func(&self) -> &ir::Function {
        &self.builder.func
    }

    /// The instructions of `inst`'s results.
    pub fn inst_results(&self, inst: Inst) -> &[Value] {
        self.builder.inst_results(inst)
    }

    /// The block the next instruction goes into, if one is open.
    pub fn current_block(&self) -> Option<Block> {
        self.builder.current_block()
    }

    pub fn create_block(&mut self) -> Block {
        self.builder.create_block()
    }

    /// Marks `block` cold: its code is laid out away from the hot path.
    pub fn set_cold_block(&mut self, block: Block) {
        self.builder.set_cold_block(block);
    }

    pub fn switch_to_block(&mut self, block: Block) {
        self.builder.switch_to_block(block);
    }

    pub fn seal_block(&mut self, block: Block) {
        self.builder.seal_block(block);
    }

    pub fn seal_all_blocks(&mut self) {
        self.builder.seal_all_blocks();
    }

    pub fn append_block_param(&mut self, block: Block, ty: Type) -> Value {
        self.builder.append_block_param(block, ty)
    }

    pub fn append_block_params_for_function_params(&mut self, block: Block) {
        self.builder.append_block_params_for_function_params(block);
    }

    pub fn block_params(&self, block: Block) -> &[Value] {
        self.builder.block_params(block)
    }

    pub fn declare_var(&mut self, ty: Type) -> Variable {
        self.builder.declare_var(ty)
    }

    pub fn def_var(&mut self, variable: Variable, value: Value) {
        self.builder.def_var(variable, value);
    }

    pub fn use_var(&mut self, variable: Variable) -> Value {
        self.builder.use_var(variable)
    }

    pub fn create_jump_table(&mut self, data: JumpTableData) -> JumpTable {
        self.builder.create_jump_table(data)
    }

    pub fn create_sized_stack_slot(&mut self, data: StackSlotData) -> StackSlot {
        self.builder.create_sized_stack_slot(data)
    }

    pub fn import_signature(&mut self, signature: ir::Signature) -> SigRef {
        self.builder.import_signature(signature)
    }

    pub fn import_function(&mut self, data: ExtFuncData) -> FuncRef {
        self.builder.import_function(data)
    }

    /// Imports the user function `name` under `signature`, as a direct call's target: colocated, not patchable.
    pub fn import_user_function(&mut self, name: ir::UserExternalName, signature: SigRef) -> FuncRef {
        let name = self.builder.func.declare_imported_user_function(name);
        self.import_function(ExtFuncData {
            name: ir::ExternalName::User(name),
            signature,
            colocated: true,
            patchable: false,
        })
    }

    pub fn create_global_value(&mut self, data: GlobalValueData) -> GlobalValue {
        self.builder.create_global_value(data)
    }

    /// The global value of the user symbol `name` (a relocation the loader patches, or a data address).
    pub fn user_symbol(&mut self, name: ir::UserExternalName, colocated: bool) -> GlobalValue {
        let func = &mut self.builder.func;
        let name = func.declare_imported_user_function(name);
        func.create_global_value(GlobalValueData::Symbol {
            name: ir::ExternalName::user(name),
            offset: ir::immediates::Imm64::new(0),
            colocated,
            tls: false,
        })
    }

    /// The memory flags of an `access` at `offset`, in its alias region (declared on first use).
    pub fn region_flags(&mut self, access: Access, offset: i32) -> MemFlagsData {
        regions::flags_at(&mut self.builder.func, access, offset)
    }

    pub fn declare_alias_region(&mut self, data: AliasRegionData) -> AliasRegion {
        self.builder.func.dfg.alias_regions.insert(data)
    }

    /// A branch target with its arguments, in the function's value pool.
    pub fn block_call(&mut self, block: Block, arguments: &[ir::BlockArg]) -> ir::BlockCall {
        self.builder.func.dfg.block_call(block, arguments)
    }

    /// Calls `callee` with `arguments` under `handler`: a `try_call` whose exception edge enters `handler` with the
    /// thrown word and its kind as its two parameters (`EXCEPTION_PAYLOADS`). The call's return address catches
    /// (`code_sites`), so the unwinder resumes there. The builder continues in the normal block, whose parameters are
    /// the callee's results.
    pub fn call_protected(&mut self, callee: FuncRef, arguments: &[ir::Value], handler: Block) -> Vec<ir::Value> {
        let signature = self.builder.func.dfg.ext_funcs[callee].signature;
        let returns: Vec<Type> = self.builder.func.dfg.signatures[signature]
            .returns
            .iter()
            .map(|abi| abi.value_type)
            .collect();
        let normal = self.create_block();
        let results: Vec<ir::Value> = returns.iter().map(|&ty| self.append_block_param(normal, ty)).collect();
        let normal_args: Vec<ir::BlockArg> = (0..returns.len()).map(|index| ir::BlockArg::TryCallRet(index as u32)).collect();
        let normal_return = self.block_call(normal, &normal_args);
        let payloads = EXCEPTION_PAYLOADS.map(ir::BlockArg::TryCallExn);
        let exception = self.block_call(handler, &payloads);
        let table = self.exception_table(signature, normal_return, exception);
        self.builder.ins().try_call(callee, arguments, table);
        self.switch_to_block(normal);
        results
    }

    /// The exception table of a `try_call` with `signature`: its normal return and one default edge to `exception`.
    fn exception_table(
        &mut self,
        signature: ir::SigRef,
        normal_return: ir::BlockCall,
        exception: ir::BlockCall,
    ) -> ir::ExceptionTable {
        self.builder.func.dfg.exception_tables.push(ir::ExceptionTableData::new(
            signature,
            normal_return,
            [ir::ExceptionTableItem::Default(exception)],
        ))
    }

    /// The block a check of `trap` jumps to: created cold on first use, and shared by every later check of it.
    pub fn trap_block(&mut self, trap: WasmTrap) -> Block {
        let index = usize::try_from(trap.compiled_status().expect("compiled code raises only listed traps"))
            .expect("a status fits a word")
            - 1;
        if let Some(block) = self.trap_blocks[index] {
            return block;
        }
        let block = self.create_block();
        self.set_cold_block(block);
        self.trap_blocks[index] = Some(block);
        block
    }

    /// Branches to the trap when `condition` is nonzero, and continues in a new block otherwise.
    pub fn trap_if(&mut self, condition: ir::Value, trap: WasmTrap) {
        let trap = self.trap_block(trap);
        let next = self.create_block();
        quench_runtime::staged::emitted_words::branch_if(self, condition, (trap, &[]), (next, &[]));
        self.switch_to_block(next);
        self.seal_block(next);
    }

    /// The trap block of each compiled trap, by status (index `status - 1`).
    pub fn trap_blocks(&self) -> [Option<Block>; COMPILED_TRAPS.len()] {
        self.trap_blocks
    }

    /// Ends the build: the function is finished and its SSA context is left empty for reuse.
    pub fn finalize(self, frontend_config: cranelift_codegen::isa::TargetFrontendConfig) {
        self.builder.finalize(frontend_config);
    }
}
