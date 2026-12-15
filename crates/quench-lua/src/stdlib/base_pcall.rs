//! Yieldable bytecode implementations of Lua 5.4 `pcall`, `xpcall`, and `ipairs` iterator.

use crate::compiler::{Helper, compile_chunk};
use quench_runtime::bytecode::{
    Atom, CallResult, CodeBuffer, FunctionDraft, GlobalBody, Handler, KeyRule, ProgramBuilder,
    Register, ThrownValueSlot, Window,
};
use quench_runtime::bytecode::{Emit as _, Operations as _};
use quench_runtime::{NativeContext, RootId, RootedError};

pub(crate) const GLOBAL_BODIES: &[GlobalBody] = &[
    GlobalBody { name: "pcall", draft: pcall },
    GlobalBody { name: "xpcall", draft: xpcall },
];

/// Install capture-free protected calls directly as program entries.
pub(crate) fn install_yieldable_pcall_xpcall(
    cx: &mut NativeContext<'_>,
    globals: RootId,
) -> Result<(), RootedError> {
    for binding in GLOBAL_BODIES {
        let mut builder = ProgramBuilder::new(KeyRule::TypedValue, format!("=({})", binding.name));
        let mut draft = (binding.draft)(&mut builder);
        draft.parent = None;
        builder.add_function(draft);
        let closure = cx.instantiate_program(builder.build_validated().map_err(RootedError::host)?)?;
        let key = cx.string_rooted(binding.name);
        cx.raw_set(globals, key, closure)?;
    }
    Ok(())
}

pub(super) fn ipairs_next(cx: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let ipairs_src = br#"
return function(t, i)
  i = i + 1
  local v = t[i]
  if v ~= nil then
    return i, v
  end
end
"#;
    let program = compile_chunk(ipairs_src, "=(ipairs)").map_err(|err| RootedError::host(err.to_string()))?;
    let factory = cx.instantiate_program(program)?;
    let undef = cx.undefined();
    cx.call_rooted(factory, undef, &[])
}

const REG_CALLEE: Register = Register::from_raw(0);
const REG_THIS: Register = Register::from_raw(1);
const REG_ARG0: Register = Register::from_raw(2);
const REG_RES_OR_ERR: Register = Register::from_raw(3);
const RET_CALL_ARG_BASE: Register = Register::from_raw(2);
const RET_CALL_ARG_COUNT: u16 = 2;
const PCALL_PARAMS: u16 = 2;
const PCALL_LOCALS: u16 = 2;
const PCALL_REGS: u16 = 5;
const PCALL_TRY_START: u32 = 3;
const PCALL_TRY_END: u32 = 4;
const PCALL_CATCH_PC: u32 = 8;
const XPCALL_VARARG_LOCAL: u32 = 2;
const XPCALL_MSGH_LOCAL: u32 = 1;
const XPCALL_MSGH_ERR_REG: Register = Register::from_raw(4);
const XPCALL_MSGH_ARG_BASE: Register = Register::from_raw(4);
const XPCALL_ERR_ERR_REG: Register = Register::from_raw(5);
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

fn make_catch(start: u32, end: u32, target: u32, reg: Register) -> Handler {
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

fn pcall(b: &mut ProgramBuilder) -> FunctionDraft {
    let mut c1 = CodeBuffer::default();
    emit_pcall_body(b, &mut c1);
    let (code, wide) = c1.into_parts();
    FunctionDraft {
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
    }
}

fn emit_pcall_body(b: &mut ProgramBuilder, c: &mut CodeBuffer) {
    let (cu, ct, cf) = (b.const_undefined(), b.const_bool(true), b.const_bool(false));
    let (a_ret, a_ret_tail) = (
        b.intern(Helper::Ret.binding()),
        b.intern(Helper::RetTail.binding()),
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

fn xpcall(b: &mut ProgramBuilder) -> FunctionDraft {
    let mut c1 = CodeBuffer::default();
    emit_xpcall_body(b, &mut c1);
    let (code, wide) = c1.into_parts();
    FunctionDraft {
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
    }
}

fn emit_xpcall_body(b: &mut ProgramBuilder, c: &mut CodeBuffer) {
    let (cu, ct, cf) = (b.const_undefined(), b.const_bool(true), b.const_bool(false));
    let cerr = b.const_str("error in error handling");
    let (a_ret, a_ret_tail) = (
        b.intern(Helper::Ret.binding()),
        b.intern(Helper::RetTail.binding()),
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
