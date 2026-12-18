//! Cranelift IR emission driver, string/closure `.rodata`, and `lua_main` entry generation.

mod budget;
mod call;
mod call_fast;
mod call_inline;
mod compile_par;
mod expr;
mod expr_ops;
mod func;
mod loops;
mod packed_store;
mod repr;
mod rt_syms;
mod stmt;
mod structs;

use cranelift_codegen::ir::types::I64;
use cranelift_codegen::ir::{self, AbiParam, InstBuilder, UserFuncName};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FuncInstBuilder, FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{DataDescription, DataId, FuncId as ClifFuncId, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};

use crate::abi::{
    fnv1a_hash, make_hdr, KIND_CLOSURE, KIND_STR, PTR_ALIGN, STATIC_BYTE_STR_SIZE,
    STR_SUB_INLINE, TAG_STR_BASE,
};
use crate::hir::{ProgramHir, StrId};
use crate::types::ProgramFacts;

use rt_syms::RtSymbols;

pub(super) const STACK_ALIGN_SHIFT: u8 = 3;
const PIC_SLOTS_INITIAL_CAP: usize = 64;
const PIC_WORDS_PER_SITE: usize = 3;

#[inline]
pub(super) fn emit<'a, 'b>(b: &'a mut FunctionBuilder<'b>) -> FuncInstBuilder<'a, 'b> {
    FunctionBuilder::ins(b)
}

pub(super) struct FuncDeclEntry {
    pub(super) direct_id: Option<ClifFuncId>,
    pub(super) wrap_id: Option<ClifFuncId>,
    pub(super) static_closure: Option<DataId>,
    pub(super) num_params: usize,
}

struct CodegenCtx<'a> {
    pub(super) module: &'a mut ObjectModule,
    pub(super) prog: &'a ProgramHir,
    pub(super) facts: &'a ProgramFacts,
    pub(super) rt: RtSymbols,
    pub(super) str_datas: Vec<Option<DataId>>,
    pub(super) struct_shapes_data: Option<DataId>,
    pub(super) func_decls: Vec<FuncDeclEntry>,
    pub(super) globals_data: DataId,
    pub(super) pic_cursor: usize,
    pub(super) pic_cap: usize,
}

pub fn compile_to_object(prog: &ProgramHir, facts: &ProgramFacts) -> Result<Vec<u8>, String> {
    let mut opt_flags = settings::builder();
    opt_flags.set("opt_level", "speed").map_err(|e| e.to_string())?;
    opt_flags.set("is_pic", "false").map_err(|e| e.to_string())?;
    let isa_opt = cranelift_native::builder()
        .map_err(|e| e.to_string())?
        .finish(settings::Flags::new(opt_flags))
        .map_err(|e| e.to_string())?;
    let mut fast_flags = settings::builder();
    fast_flags.set("opt_level", "none").map_err(|e| e.to_string())?;
    fast_flags.set("is_pic", "false").map_err(|e| e.to_string())?;
    let isa_fast = cranelift_native::builder()
        .map_err(|e| e.to_string())?
        .finish(settings::Flags::new(fast_flags))
        .map_err(|e| e.to_string())?;
    let obj_builder = ObjectBuilder::new(isa_opt.clone(), "quench_lua_native", cranelift_module::default_libcall_names())
        .map_err(|e| e.to_string())?;
    let mut module = ObjectModule::new(obj_builder);
    let rt = RtSymbols::declare(&mut module)?;
    let str_datas = emit_static_strings(&mut module, &prog.strings)?;
    let struct_shapes_data =
        structs::emit_struct_shape_tables(&mut module, prog, facts, &str_datas, rt.ascii_singles)?;
    let func_decls = declare_lua_funcs(&mut module, prog, facts, rt.dead_call)?;
    let pic_cap = PIC_SLOTS_INITIAL_CAP.max(prog.funcs.len() * PIC_SLOTS_INITIAL_CAP);
    let globals_data = declare_globals_bss(&mut module, prog.num_globals, pic_cap)?;
    let mut ctx = CodegenCtx {
        module: &mut module,
        prog,
        facts,
        rt,
        str_datas,
        struct_shapes_data,
        func_decls,
        globals_data,
        pic_cursor: prog.num_globals,
        pic_cap,
    };
    let mut pending = compile_all_funcs(&mut ctx);
    pending.push(emit_lua_main(&mut ctx)?);
    compile_par::compile_and_define_all(ctx.module, &*isa_opt, &*isa_fast, pending)?;
    let product = module.finish();
    product.emit().map_err(|e| e.to_string())
}

fn emit_static_strings(module: &mut ObjectModule, strings: &[Vec<u8>]) -> Result<Vec<Option<DataId>>, String> {
    let mut ids = Vec::with_capacity(strings.len());
    let mut desc = DataDescription::new();
    for (idx, bytes) in strings.iter().enumerate() {
        if bytes.len() == 1 {
            ids.push(None);
            continue;
        }
        let name = format!("__lua_str_{idx}");
        let id = module.declare_data(&name, Linkage::Local, false, false).map_err(|e| e.to_string())?;
        let mut raw = Vec::with_capacity(crate::abi::STR_INLINE_DATA_OFF + bytes.len() + 1);
        raw.extend_from_slice(&make_hdr(KIND_STR, STR_SUB_INLINE, 0).to_le_bytes());
        raw.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        raw.extend_from_slice(&fnv1a_hash(bytes).to_le_bytes());
        raw.extend_from_slice(bytes);
        raw.push(0);
        desc.clear();
        desc.define(raw.into_boxed_slice());
        desc.set_align(PTR_ALIGN as u64);
        module.define_data(id, &desc).map_err(|e| e.to_string())?;
        ids.push(Some(id));
    }
    Ok(ids)
}

fn declare_lua_funcs(
    module: &mut ObjectModule,
    prog: &ProgramHir,
    facts: &ProgramFacts,
    dead_call: ClifFuncId,
) -> Result<Vec<FuncDeclEntry>, String> {
    let call_conv = module.isa().default_call_conv();
    let mut decls = Vec::with_capacity(prog.funcs.len());
    for (fidx, f) in prog.funcs.iter().enumerate() {
        if !facts.func_reachable[fidx] {
            let static_closure = if facts.func_needs_closure[fidx] {
                Some(define_static_closure(module, f.id.0, dead_call)?)
            } else {
                None
            };
            decls.push(FuncDeclEntry {
                direct_id: None,
                wrap_id: None,
                static_closure,
                num_params: f.params.len(),
            });
            continue;
        }
        let direct_sig = func::direct_lua_sig(prog, facts, call_conv, fidx);
        let direct_name = format!("__lua_fn_{}", f.id.0);
        let direct_id = module
            .declare_function(&direct_name, Linkage::Local, &direct_sig)
            .map_err(|e| e.to_string())?;
        let wrap_id = if facts.func_needs_closure[fidx] {
            let wrap_sig = uniform_lua_sig(call_conv);
            let wrap_name = format!("__lua_wrap_{}", f.id.0);
            Some(
                module
                    .declare_function(&wrap_name, Linkage::Local, &wrap_sig)
                    .map_err(|e| e.to_string())?,
            )
        } else {
            None
        };
        let static_closure = if f.upvals.is_empty() && let Some(wid) = wrap_id {
            Some(define_static_closure(module, f.id.0, wid)?)
        } else {
            None
        };
        decls.push(FuncDeclEntry {
            direct_id: Some(direct_id),
            wrap_id,
            static_closure,
            num_params: f.params.len(),
        });
    }
    Ok(decls)
}

fn define_static_closure(module: &mut ObjectModule, id_num: u32, wrap_id: ClifFuncId) -> Result<DataId, String> {
    let name = format!("__lua_scls_{id_num}");
    let id = module.declare_data(&name, Linkage::Local, false, false).map_err(|e| e.to_string())?;
    let mut desc = DataDescription::new();
    let mut bytes = Vec::with_capacity(crate::abi::CLOSURE_ENV_OFF);
    bytes.extend_from_slice(&make_hdr(KIND_CLOSURE, 0, 0).to_le_bytes());
    bytes.extend_from_slice(&0_u64.to_le_bytes());
    desc.define(bytes.into_boxed_slice());
    let fref = module.declare_func_in_data(wrap_id, &mut desc);
    desc.write_function_addr(crate::abi::CLOSURE_FN_OFF as u32, fref);
    desc.set_align(PTR_ALIGN as u64);
    module.define_data(id, &desc).map_err(|e| e.to_string())?;
    Ok(id)
}

pub(super) fn uniform_lua_sig(call_conv: cranelift_codegen::isa::CallConv) -> ir::Signature {
    let mut sig = ir::Signature::new(call_conv);
    sig.params.push(AbiParam::new(I64));
    sig.params.push(AbiParam::new(I64));
    sig.params.push(AbiParam::new(I64));
    sig.returns.push(AbiParam::new(I64));
    sig
}

fn declare_globals_bss(module: &mut ObjectModule, num_globals: usize, pic_cap: usize) -> Result<DataId, String> {
    let total_words = (num_globals + pic_cap * PIC_WORDS_PER_SITE).max(1);
    let id = module.declare_data("__lua_globals_arr", Linkage::Local, true, false).map_err(|e| e.to_string())?;
    let mut desc = DataDescription::new();
    desc.define_zeroinit(total_words * PTR_ALIGN);
    desc.set_align(PTR_ALIGN as u64);
    module.define_data(id, &desc).map_err(|e| e.to_string())?;
    Ok(id)
}

fn compile_all_funcs(ctx: &mut CodegenCtx<'_>) -> Vec<compile_par::PendingFunc> {
    let hot = compile_par::compute_hot_funcs(ctx.prog, ctx.facts);
    let mut fb_ctx = FunctionBuilderContext::new();
    let mut pending = Vec::new();
    for fidx in 0..ctx.prog.funcs.len() {
        if !ctx.facts.func_reachable[fidx] {
            continue;
        }
        let is_hot = hot[fidx];
        pending.push(func::compile_lua_func(ctx, &mut fb_ctx, fidx, is_hot));
        if ctx.func_decls[fidx].wrap_id.is_some() {
            let wrap_hot = is_hot && ctx.facts.func_escapes[fidx];
            pending.push(func::compile_uniform_wrapper(ctx, &mut fb_ctx, fidx, wrap_hot));
        }
    }
    pending
}

fn emit_lua_main(ctx: &mut CodegenCtx<'_>) -> Result<compile_par::PendingFunc, String> {
    let mut sig = ir::Signature::new(ctx.module.isa().default_call_conv());
    sig.returns.push(AbiParam::new(I64));
    let id = ctx.module.declare_function("lua_main", Linkage::Export, &sig).map_err(|e| e.to_string())?;
    let mut func = ir::Function::with_name_signature(UserFuncName::user(0, 0), sig);
    let mut fb_ctx = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut func, &mut fb_ctx);
    let entry = b.create_block();
    b.switch_to_block(entry);
    b.seal_block(entry);
    init_globals_and_call_chunk(ctx, &mut b);
    b.finalize(ctx.module.isa().frontend_config());
    Ok(compile_par::PendingFunc { id, func, hot: false })
}

fn init_globals_and_call_chunk(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>) {
    let g_base_gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let g_base = emit(b).symbol_value(I64, g_base_gv);
    let g_ptr_gv = ctx.module.declare_data_in_func(ctx.rt.global_roots_ptr, b.func);
    let g_ptr_addr = emit(b).symbol_value(I64, g_ptr_gv);
    emit(b).store(ir::MemFlagsData::trusted(), g_base, g_ptr_addr, 0);
    let total_words = ctx.pic_cursor.max(1);
    let nil_val = emit(b).iconst(I64, crate::abi::VAL_NIL as i64);
    let hdr = b.create_block();
    let body_blk = b.create_block();
    let done_blk = b.create_block();
    b.append_block_param(hdr, I64);
    let zero = emit(b).iconst(I64, 0);
    let total_v = emit(b).iconst(I64, total_words as i64);
    emit(b).jump(hdr, &[zero.into()]);
    b.switch_to_block(hdr);
    let idx = b.block_params(hdr)[0];
    let cond = emit(b).icmp(ir::condcodes::IntCC::UnsignedLessThan, idx, total_v);
    emit(b).brif(cond, body_blk, &[], done_blk, &[]);
    b.switch_to_block(body_blk);
    b.seal_block(body_blk);
    let off = emit(b).imul_imm_s(idx, PTR_ALIGN as i64);
    let addr = emit(b).iadd(g_base, off);
    emit(b).store(ir::MemFlagsData::trusted(), nil_val, addr, 0);
    let next = emit(b).iadd_imm_s(idx, 1);
    emit(b).jump(hdr, &[next.into()]);
    b.seal_block(hdr);
    b.switch_to_block(done_blk);
    b.seal_block(done_blk);
    let g_len_gv = ctx.module.declare_data_in_func(ctx.rt.global_roots_len, b.func);
    let g_len_addr = emit(b).symbol_value(I64, g_len_gv);
    let len_v = emit(b).iconst(I64, total_words as i64);
    emit(b).store(ir::MemFlagsData::trusted(), len_v, g_len_addr, 0);
    if let Some(shapes_id) = ctx.struct_shapes_data {
        let s_gv = ctx.module.declare_data_in_func(shapes_id, b.func);
        let s_addr = emit(b).symbol_value(I64, s_gv);
        let p_gv = ctx.module.declare_data_in_func(ctx.rt.struct_shapes_ptr, b.func);
        let p_addr = emit(b).symbol_value(I64, p_gv);
        emit(b).store(ir::MemFlagsData::trusted(), s_addr, p_addr, 0);
    }
    let chunk_id = ctx.func_decls[0].direct_id.expect("chunk entry reachable");
    let chunk_ref = ctx.module.declare_func_in_func(chunk_id, b.func);
    let call_inst = emit(b).call(chunk_ref, &[]);
    let res = b.inst_results(call_inst)[0];
    emit(b).return_(&[res]);
}

impl CodegenCtx<'_> {
    pub(super) fn alloc_pic_slot(&mut self) -> Option<usize> {
        let end = self.prog.num_globals + self.pic_cap * PIC_WORDS_PER_SITE;
        if self.pic_cursor + PIC_WORDS_PER_SITE > end {
            return None;
        }
        let slot = self.pic_cursor;
        self.pic_cursor += PIC_WORDS_PER_SITE;
        Some(slot)
    }

    pub(super) fn str_val_expr(&mut self, b: &mut FunctionBuilder<'_>, id: StrId) -> ir::Value {
        let addr = match self.str_datas[id.0 as usize] {
            Some(data_id) => {
                let gv = self.module.declare_data_in_func(data_id, b.func);
                emit(b).symbol_value(I64, gv)
            }
            None => {
                let byte = self.prog.strings[id.0 as usize][0];
                let gv = self.module.declare_data_in_func(self.rt.ascii_singles, b.func);
                let base = emit(b).symbol_value(I64, gv);
                let off = (byte as usize * STATIC_BYTE_STR_SIZE) as i64;
                emit(b).iadd_imm_s(base, off)
            }
        };
        let tag = emit(b).iconst(I64, TAG_STR_BASE as i64);
        emit(b).bor(addr, tag)
    }
}
