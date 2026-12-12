//! Yieldable bytecode implementations of Lua 5.4 `pcall`, `xpcall`, and `ipairs` iterator.

use crate::compiler::compile_chunk;
use quench_runtime::bytecode::{
    Atom, CallResult, CodeBuffer, FunctionDraft, Handler, KeyRule, ProgramBuilder, ThrownValueSlot,
    Window,
};
use quench_runtime::bytecode::{Emit as _, Operations as _};
use quench_runtime::{NativeContext, RootId, RootedError};

/// Instantiates yieldable bytecode `pcall`, `xpcall`, and `ipairs` iterator helper into globals.
pub(crate) fn install_yieldable_pcall_xpcall(
    cx: &mut NativeContext<'_>,
    globals: RootId,
) -> Result<(), RootedError> {
    let pcall_fn = build_pcall_closure(cx)?;
    let xpcall_fn = build_xpcall_closure(cx)?;
    let kp = cx.string_rooted("pcall");
    cx.raw_set(globals, kp, pcall_fn)?;
    let kx = cx.string_rooted("xpcall");
    cx.raw_set(globals, kx, xpcall_fn)?;

    let ipairs_src = br#"
return function(t, i)
  i = i + 1
  local v = t[i]
  if v ~= nil then
    return i, v
  end
end
"#;
    if let Ok(ip_prog) = compile_chunk(ipairs_src, "=(ipairs)") {
        let factory = cx.instantiate_program(ip_prog)?;
        let undef = cx.undefined();
        let aux = cx.call_rooted(factory, undef, &[])?;
        let ki = cx.string_rooted("\0host:qlua_ipairs_next");
        cx.raw_set(globals, ki, aux)?;
    }
    Ok(())
}

fn add_wrapper_fn(b: &mut ProgramBuilder) {
    let mut code = CodeBuffer::default();
    code.emit_make_closure(0, 1);
    code.emit_return(0, quench_runtime::bytecode::RETURN_MODE_SINGLE);
    let (code, wide) = code.into_parts();
    b.add_function(FunctionDraft {
        registers: 1,
        code,
        wide,
        ..Default::default()
    });
}

const REG_CALLEE: u16 = 0;
const REG_THIS: u16 = 1;
const REG_ARG0: u16 = 2;
const REG_RES_OR_ERR: u16 = 3;
const RET_CALL_ARG_BASE: u16 = 2;
const RET_CALL_ARG_COUNT: u16 = 2;
const PCALL_PARAMS: u16 = 2;
const PCALL_LOCALS: u16 = 2;
const PCALL_REGS: u16 = 5;
const PCALL_TRY_START: u32 = 3;
const PCALL_TRY_END: u32 = 4;
const PCALL_CATCH_PC: u32 = 8;
const XPCALL_VARARG_LOCAL: u32 = 2;
const XPCALL_MSGH_LOCAL: u32 = 1;
const XPCALL_MSGH_ERR_REG: u16 = 4;
const XPCALL_MSGH_ARG_BASE: u16 = 4;
const XPCALL_ERR_ERR_REG: u16 = 5;
const XPCALL_PARAMS: u16 = 3;
const XPCALL_LOCALS: u16 = 3;
const XPCALL_REGS: u16 = 6;
const XPCALL_FAIL_TRY_START: u32 = 10;
const XPCALL_FAIL_TRY_END: u32 = 11;
const XPCALL_FAIL_CATCH_PC: u32 = 15;

fn emit_ret_call(c: &mut CodeBuffer, site: u16, atom: Atom, cu: u32, flag_const: u32) {
    c.emit_load_name(REG_CALLEE, site, atom);
    c.emit_load_const(REG_THIS, cu);
    c.emit_load_const(REG_ARG0, flag_const);
    c.call(
        CallResult::Returned(REG_CALLEE),
        REG_CALLEE,
        REG_THIS,
        Window {
            base: RET_CALL_ARG_BASE,
            count: RET_CALL_ARG_COUNT,
        },
    );
}

fn instantiate_closure(
    cx: &mut NativeContext<'_>,
    b: ProgramBuilder,
) -> Result<RootId, RootedError> {
    let prog = b.build_validated().map_err(RootedError::host)?;
    let factory = cx.instantiate_program(prog)?;
    let undef = cx.undefined();
    cx.call_rooted(factory, undef, &[])
}

fn make_catch(start: u32, end: u32, target: u32, reg: u16) -> Handler {
    Handler {
        start,
        end,
        target,
        slot: Some(ThrownValueSlot::Register(reg)),
        return_target: None,
        return_slot: None,
        with_depth: 0,
    }
}

fn build_pcall_closure(cx: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let mut b = ProgramBuilder::new(KeyRule::TypedValue, "=(pcall)");
    add_wrapper_fn(&mut b);
    let mut c1 = CodeBuffer::default();
    emit_pcall_body(&mut b, &mut c1);
    let (code, wide) = c1.into_parts();
    b.add_function(FunctionDraft {
        parent: Some(0),
        params: PCALL_PARAMS,
        locals: PCALL_LOCALS,
        registers: PCALL_REGS,
        rest: true,
        strict: true,
        handlers: vec![make_catch(
            PCALL_TRY_START,
            PCALL_TRY_END,
            PCALL_CATCH_PC,
            REG_RES_OR_ERR,
        )],
        code,
        wide,
        ..Default::default()
    });
    instantiate_closure(cx, b)
}

fn emit_pcall_body(b: &mut ProgramBuilder, c: &mut CodeBuffer) {
    let (cu, ct, cf) = (b.const_undefined(), b.const_bool(true), b.const_bool(false));
    let (a_ret, a_ret_tail) = (
        b.intern("\0host:qlua_ret"),
        b.intern("\0host:qlua_ret_tail"),
    );
    let (s1, s2) = (b.next_cache_site(), b.next_cache_site());
    c.emit_load_local(REG_CALLEE, 0, 0, 0);
    c.emit_load_const(REG_THIS, cu);
    c.emit_load_local(REG_ARG0, 0, 0, 1);
    c.call_spread(
        CallResult::To(REG_RES_OR_ERR),
        REG_CALLEE,
        REG_THIS,
        REG_ARG0,
    );
    emit_ret_call(c, s1, a_ret_tail, cu, ct);
    emit_ret_call(c, s2, a_ret, cu, cf);
}

fn build_xpcall_closure(cx: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let mut b = ProgramBuilder::new(KeyRule::TypedValue, "=(xpcall)");
    add_wrapper_fn(&mut b);
    let mut c1 = CodeBuffer::default();
    emit_xpcall_body(&mut b, &mut c1);
    let (code, wide) = c1.into_parts();
    b.add_function(FunctionDraft {
        parent: Some(0),
        params: XPCALL_PARAMS,
        locals: XPCALL_LOCALS,
        registers: XPCALL_REGS,
        rest: true,
        strict: true,
        handlers: vec![
            make_catch(
                PCALL_TRY_START,
                PCALL_TRY_END,
                PCALL_CATCH_PC,
                XPCALL_MSGH_ERR_REG,
            ),
            make_catch(
                XPCALL_FAIL_TRY_START,
                XPCALL_FAIL_TRY_END,
                XPCALL_FAIL_CATCH_PC,
                XPCALL_ERR_ERR_REG,
            ),
        ],
        code,
        wide,
        ..Default::default()
    });
    instantiate_closure(cx, b)
}

fn emit_xpcall_body(b: &mut ProgramBuilder, c: &mut CodeBuffer) {
    let (cu, ct, cf) = (b.const_undefined(), b.const_bool(true), b.const_bool(false));
    let cerr = b.const_str("error in error handling");
    let (a_ret, a_ret_tail) = (
        b.intern("\0host:qlua_ret"),
        b.intern("\0host:qlua_ret_tail"),
    );
    let (s1, s2, s3) = (
        b.next_cache_site(),
        b.next_cache_site(),
        b.next_cache_site(),
    );
    c.emit_load_local(REG_CALLEE, 0, 0, 0);
    c.emit_load_const(REG_THIS, cu);
    c.emit_load_local(REG_ARG0, 0, 0, XPCALL_VARARG_LOCAL);
    c.call_spread(
        CallResult::To(REG_RES_OR_ERR),
        REG_CALLEE,
        REG_THIS,
        REG_ARG0,
    );
    emit_ret_call(c, s1, a_ret_tail, cu, ct);
    emit_xpcall_msgh_fallback(c, s2, s3, a_ret, cu, cf, cerr);
}

fn emit_xpcall_msgh_fallback(
    c: &mut CodeBuffer,
    s2: u16,
    s3: u16,
    a_ret: Atom,
    cu: u32,
    cf: u32,
    cerr: u32,
) {
    c.emit_load_local(REG_CALLEE, 0, 0, XPCALL_MSGH_LOCAL);
    c.emit_load_const(REG_THIS, cu);
    c.call(
        CallResult::To(REG_RES_OR_ERR),
        REG_CALLEE,
        REG_THIS,
        Window {
            base: XPCALL_MSGH_ARG_BASE,
            count: 1,
        },
    );
    emit_ret_call(c, s2, a_ret, cu, cf);
    c.emit_load_name(REG_CALLEE, s3, a_ret);
    c.emit_load_const(REG_THIS, cu);
    c.emit_load_const(REG_ARG0, cf);
    c.emit_load_const(REG_RES_OR_ERR, cerr);
    c.call(
        CallResult::Returned(REG_CALLEE),
        REG_CALLEE,
        REG_THIS,
        Window {
            base: RET_CALL_ARG_BASE,
            count: RET_CALL_ARG_COUNT,
        },
    );
}
