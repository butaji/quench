//! Instruction classification and field/global/math snapshot collection for `u-jit`.

use super::super::NativeFieldLoad;
use super::insert_sorted;
use crate::compiled::object_slots::{InheritedConstantOps1, NativeFieldLoadOps1};
use quench_edge::ShapeId;
use quench_rows::Dep;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Atom, FieldBase, FieldLookup, Register};
use quench_runtime::folded_roots::FoldedRoots;
use quench_runtime::staged::call_native::MathCall;
use quench_runtime::staged::property::StoreArm;
use quench_runtime::staged::{CallOperation, Callee, DecodeContext, Operation};
use quench_runtime::tier_surface::GlobalFact;
use quench_runtime::typed_ir::Type;
use quench_runtime::value::Value;
use quench_runtime::vm::global_facts::GlobalRead;
use quench_runtime::vm::number::math_call;

#[derive(Clone, Copy)]
pub struct FieldReadEntry {
    pub shape: ShapeId,
    pub slot: u16,
    pub storage_len: usize,
    pub formed: Option<u32>,
    pub ty: Type,
}

#[derive(Clone, Copy)]
pub struct ProtoConst {
    pub link: u32,
    pub value: u64,
}

#[derive(Clone)]
pub enum FieldReadSnap {
    Own(FieldReadEntry),
    Inherited {
        shape: ShapeId,
        holder: ShapeId,
        constants: Box<[ProtoConst]>,
    },
    ArrayLength,
}

#[derive(Clone, Copy)]
pub struct FieldStoreSnap {
    pub shape: ShapeId,
    pub slot: u16,
    pub slot_ty: Type,
}

#[derive(Clone, Copy)]
pub enum GlobalSnap {
    Constant(Value),
    Held { value: Value, ty: Type },
}

#[derive(Clone, Copy)]
pub struct MathSite {
    pub callee: Register,
    pub expected_callee: u64,
    pub call: MathCall,
    pub first: Register,
    pub second: Option<Register>,
    pub result: Register,
}

pub(in crate::compiled::u_jit) struct SnapshotCollector {
    pub roots: FoldedRoots,
    pub shape_deps: Vec<ShapeId>,
    pub departure_deps: Vec<Dep>,
    pub slot_deps: Vec<quench_runtime::code_dependencies::SlotDependency>,
    pub field_cache_deps: Vec<quench_rows::Dep>,
    pub holders: Vec<u32>,
    pub chains: Vec<quench_runtime::code_dependencies::PrototypeChain>,
    pub global_facts: Vec<GlobalFact>,
    pub realm_proof: Option<(u64, i32)>,
    pub uses_heap: bool,
    pub uses_captures: bool,
    pub uses_this: bool,
}

impl SnapshotCollector {
    pub(super) fn new() -> Self {
        Self {
            roots: FoldedRoots::default(),
            shape_deps: Vec::new(),
            departure_deps: Vec::new(),
            slot_deps: Vec::new(),
            field_cache_deps: Vec::new(),
            holders: Vec::new(),
            chains: Vec::new(),
            global_facts: Vec::new(),
            realm_proof: None,
            uses_heap: false,
            uses_captures: false,
            uses_this: false,
        }
    }

    pub(in crate::compiled::u_jit) fn note_field_load(&mut self, load: &NativeFieldLoad) {
        if let Some(shape) = load.shape() {
            self.shape_deps.push(shape);
        }
        if let Some(holder) = load.holder {
            let id = ShapeId::from_raw(holder);
            self.shape_deps.push(id);
            self.departure_deps.push(Dep::shape(id));
        }
        if let Some(dep) = load.slot_dependency() {
            self.slot_deps.push(dep);
        }
        self.field_cache_deps.push(Dep::owner(quench_rows::binding::spaces::FIELD_CACHE, load.cache));
    }
}

pub(in crate::compiled::u_jit) struct SiteInputs<'a> {
    pub program: &'a quench_runtime::bytecode::ResidualProgram,
    pub function_id: u32,
    pub header: u32,
    pub instructions: &'a [quench_runtime::bytecode::WideInstruction],
    pub stores: bool,
    pub reads: &'a dyn Fn(u16) -> Vec<std::rc::Rc<NativeFieldLoad>>,
    pub globals: Option<&'a quench_runtime::vm::global_facts::GlobalReads>,
    pub store_loads: &'a [(u16, Vec<std::rc::Rc<NativeFieldLoad>>)],
    pub native_at: &'a dyn Fn(usize) -> Option<(Value, quench_runtime::tier_surface::Native, u32)>,
    pub stored_captures: &'a [u16],
}

pub(in crate::compiled::u_jit) struct BuildCtx<'a, 'b> {
    pub input: &'a SiteInputs<'b>,
    pub field_table: &'a [Option<Vec<std::rc::Rc<NativeFieldLoad>>>],
    pub length_atom: Option<Atom>,
    pub field_reads: Vec<(u16, FieldReadSnap)>,
    pub field_stores: Vec<(u16, FieldStoreSnap)>,
    pub globals: Vec<(u32, GlobalSnap)>,
    pub math_calls: Vec<(u32, MathSite)>,
    pub collect: &'a mut SnapshotCollector,
}

pub(super) fn classify_instructions(ctx: &mut BuildCtx<'_, '_>) -> BitSet {
    let header = ctx.input.header;
    let insns = ctx.input.instructions;
    let method_sites = DecodeContext::of(ctx.input.program).method_sites;
    let mut admitted = BitSet::new(insns.len());
    for (offset, &insn) in insns.iter().enumerate() {
        let pc = header + offset as u32;
        let constant_at = |idx: usize| {
            ctx.input
                .program
                .constants
                .get(idx)
                .and_then(crate::compiled::facts::immediate)
                .map(quench_runtime::staged::Constant::untyped)
        };
        let decode_ctx = DecodeContext {
            constants: &[],
            constant_at: Some(&constant_at),
            method_sites,
        };
        let op = super::decode_ujit_op::<u64, (), _>(insn, decode_ctx, (|| (), ()));
        if op.as_ref().is_some_and(|(op, returns)| (!*returns || admit_return(ctx)) && admit_op(ctx, pc, op)) {
            admitted.insert(offset);
        }
    }
    admitted
}

fn admit_op(ctx: &mut BuildCtx<'_, '_>, pc: u32, op: &Operation<u64, ()>) -> bool {
    if admit_pure_op(op) || admit_env_or_global(ctx, pc, op) {
        return true;
    }
    match *op {
        Operation::GetField { base, lookup, .. } => admit_get_field(ctx, pc, base, lookup),
        Operation::SetField { base, site, .. } => admit_set_field(ctx, base, site),
        Operation::ElementRead { .. } | Operation::ElementWrite { .. } => {
            ctx.collect.uses_heap = true;
            true
        }
        _ => false,
    }
}

fn admit_env_or_global(ctx: &mut BuildCtx<'_, '_>, pc: u32, op: &Operation<u64, ()>) -> bool {
    match *op {
        Operation::LoadThis { .. } => {
            ctx.collect.uses_this = true;
            true
        }
        Operation::LoadCapture { depth, slot, root, .. } => {
            let ok = depth == 0 && !root && !ctx.input.stored_captures.contains(&slot);
            ctx.collect.uses_captures |= ok;
            ok
        }
        Operation::LoadEnvLocal { .. } => {
            if !ctx.input.stores {
                return false;
            }
            ctx.collect.uses_heap = true;
            true
        }
        Operation::LoadName { receiver, .. } => admit_load_name(ctx, pc, receiver),
        Operation::Call(CallOperation::Site(site)) => admit_call(ctx, pc, site),
        Operation::Return { .. } => admit_return(ctx),
        _ => false,
    }
}

fn admit_return(ctx: &mut BuildCtx<'_, '_>) -> bool {
    if !ctx.input.program.function(ctx.input.function_id as usize).handlers.is_empty() {
        return false;
    }
    // `LANE_BODY_RETURNED` writes `returned_pc` into the dispatch payload, so `Crossing::Bare` is excluded.
    ctx.collect.uses_heap = true;
    true
}

fn admit_pure_op(op: &Operation<u64, ()>) -> bool {
    admit_control_or_reg(op) || admit_logic_or_num(op)
}

fn admit_control_or_reg(op: &Operation<u64, ()>) -> bool {
    matches!(
        *op,
        Operation::Nop
            | Operation::Move { .. }
            | Operation::LoadConst { .. }
            | Operation::Void { .. }
            | Operation::Jump
            | Operation::JumpIf { .. }
            | Operation::CompareJump { .. }
    )
}

fn admit_logic_or_num(op: &Operation<u64, ()>) -> bool {
    matches!(
        *op,
        Operation::LogicalNot { .. }
            | Operation::Equality { .. }
            | Operation::TypeofIndex { .. }
            | Operation::TypeofTest { .. }
            | Operation::Number(_)
            | Operation::CountedLoop(_)
    )
}

fn lookup_field_loads(ctx: &BuildCtx<'_, '_>, site: u16) -> Vec<std::rc::Rc<NativeFieldLoad>> {
    ctx.field_table
        .get(usize::from(site))
        .and_then(Option::as_ref)
        .filter(|v| !v.is_empty())
        .cloned()
        .unwrap_or_else(|| (ctx.input.reads)(site))
}

fn admit_get_field(ctx: &mut BuildCtx<'_, '_>, pc: u32, base: FieldBase, lookup: FieldLookup) -> bool {
    if !ctx.input.stores {
        return false;
    }
    if let Some(&GlobalRead::NativeMember { value, holder, folds: true, .. }) =
        ctx.input.globals.as_ref().and_then(|g| g.get(&(pc as usize)))
    {
        ctx.collect.roots.embed_heap_identity(value);
        if holder != 0 {
            ctx.collect.holders.push(holder);
        }
        insert_sorted(&mut ctx.globals, pc, GlobalSnap::Constant(value));
        return true;
    }
    if base == FieldBase::THIS {
        ctx.collect.uses_this = true;
    }
    let FieldLookup::Atom { atom, cache_site, .. } = lookup else {
        return false;
    };
    if super::lookup_sorted(&ctx.field_reads, cache_site).is_some() {
        ctx.collect.uses_heap = true;
        return true;
    }
    admit_new_field_read(ctx, atom, cache_site)
}

fn admit_new_field_read(ctx: &mut BuildCtx<'_, '_>, atom: Atom, cache_site: u16) -> bool {
    let loads = lookup_field_loads(ctx, cache_site);
    if let [load] = loads.as_slice()
        && let Some(snap) = snapshot_field_read(ctx.collect, load)
    {
        insert_sorted(&mut ctx.field_reads, cache_site, snap);
        ctx.collect.uses_heap = true;
        return true;
    }
    if loads.is_empty() && ctx.length_atom == Some(atom) {
        insert_sorted(&mut ctx.field_reads, cache_site, FieldReadSnap::ArrayLength);
        ctx.collect.uses_heap = true;
        return true;
    }
    false
}

fn snapshot_field_read(
    collect: &mut SnapshotCollector,
    load: &NativeFieldLoad,
) -> Option<FieldReadSnap> {
    if load.function_shape || load.guessed() || load.absent {
        return None;
    }
    let shape = load.shape()?;
    if load.holder.is_none() {
        collect.note_field_load(load);
        return Some(FieldReadSnap::Own(FieldReadEntry {
            shape,
            slot: load.slot,
            storage_len: load.storage_len,
            formed: load.formed,
            ty: load.ty,
        }));
    }
    let inherited = load.inherited?;
    let holder = load.holder?;
    collect.note_field_load(load);
    collect.holders.push(holder);
    collect.chains.extend(inherited.chains());
    let constants = inherited
        .values()
        .iter()
        .map(|&(link, value)| {
            collect.roots.embed_heap_identity(value);
            ProtoConst { link, value: value.to_bits() }
        })
        .collect();
    Some(FieldReadSnap::Inherited {
        shape,
        holder: ShapeId::from_raw(holder),
        constants,
    })
}

fn store_loads_for_site(ctx: &BuildCtx<'_, '_>, site: u16) -> Vec<std::rc::Rc<NativeFieldLoad>> {
    ctx.input
        .store_loads
        .iter()
        .find(|(s, _)| *s == site)
        .map(|(_, l)| l.clone())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| lookup_field_loads(ctx, site))
}

fn admit_set_field(ctx: &mut BuildCtx<'_, '_>, base: Option<Register>, site: u16) -> bool {
    if !ctx.input.stores {
        return false;
    }
    if base.is_none() {
        ctx.collect.uses_this = true;
    }
    if super::lookup_sorted(&ctx.field_stores, site).is_some() {
        ctx.collect.uses_heap = true;
        return true;
    }
    let loads = store_loads_for_site(ctx, site);
    let [load] = loads.as_slice() else {
        return false;
    };
    if load.holder.is_some() || load.function_shape || load.guessed() {
        return false;
    }
    let Some(shape) = load.shape() else {
        return false;
    };
    if StoreArm::of((shape, load.slot), load.ty, load.ty).is_none() {
        return false;
    }
    ctx.collect.note_field_load(load);
    insert_sorted(&mut ctx.field_stores, site, FieldStoreSnap { shape, slot: load.slot, slot_ty: load.ty });
    ctx.collect.uses_heap = true;
    true
}

fn admit_load_name(ctx: &mut BuildCtx<'_, '_>, pc: u32, receiver: Option<Register>) -> bool {
    if receiver.is_some() || !ctx.input.stores {
        return false;
    }
    let Some(read) = ctx.input.globals.as_ref().and_then(|g| g.get(&(pc as usize))) else {
        return false;
    };
    match *read {
        GlobalRead::Constant(value) => {
            ctx.collect.roots.embed_heap_identity(value);
            insert_sorted(&mut ctx.globals, pc, GlobalSnap::Constant(value));
            true
        }
        GlobalRead::Stable { value, ty, fact, global, realm_offset } => {
            if let Some(prev) = ctx.collect.realm_proof
                && prev != (global.to_bits(), realm_offset)
            {
                return false;
            }
            ctx.collect.realm_proof = Some((global.to_bits(), realm_offset));
            ctx.collect.roots.embed_heap_identity(value);
            ctx.collect.roots.embed_heap_identity(global);
            ctx.collect.global_facts.push(fact);
            insert_sorted(&mut ctx.globals, pc, GlobalSnap::Held { value, ty });
            true
        }
        _ => false,
    }
}

fn admit_call(
    ctx: &mut BuildCtx<'_, '_>,
    pc: u32,
    site: quench_runtime::staged::Invocation,
) -> bool {
    let Some((callee_val, holder, math_site)) = build_math_site(ctx, pc, site) else {
        return false;
    };
    ctx.collect.roots.embed_heap_identity(callee_val);
    if holder != 0 {
        ctx.collect.holders.push(holder);
    }
    insert_sorted(&mut ctx.math_calls, pc, math_site);
    true
}

fn build_math_site(
    ctx: &BuildCtx<'_, '_>,
    pc: u32,
    site: quench_runtime::staged::Invocation,
) -> Option<(Value, u32, MathSite)> {
    if site.returns || site.forwards {
        return None;
    }
    let Callee::Register(callee_reg) = site.callee else {
        return None;
    };
    let (callee_val, native, holder) = (ctx.input.native_at)(pc as usize)?;
    let call = math_call(native).filter(|c| c.is_row())?;
    if site.arguments.count() != call.arity() {
        return None;
    }
    let mut args = site.arguments.registers(&ctx.input.program.method_arguments);
    let first = args.next()?;
    let second = args.next();
    let ms = MathSite {
        callee: callee_reg,
        expected_callee: callee_val.to_bits(),
        call,
        first,
        second,
        result: site.result,
    };
    Some((callee_val, holder, ms))
}
