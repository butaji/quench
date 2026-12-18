//! Closed-world native ELF compiler and `memfd_create`/`execveat` runner for Lua 5.4 chunks.

pub mod abi;
mod codegen;
mod elf_link;
mod exec;
mod expand;
mod gate;
mod hir;
mod mini_eval;
mod resolve;
mod resolve_clean;
mod resolve_fold;
mod resolve_inline;
mod resolve_inline_ir;
mod resolve_modules;
mod resolve_post;
mod types;
mod types_arrays;
mod types_effects;
mod types_lattice;
mod types_live;
mod types_methods;
mod types_scan;
mod types_structs;

use std::process::ExitCode;

use quench_lua::ast::Block;
use quench_lua::parser::parse_chunk;

use crate::abi::fits_i48;

#[derive(Default, Clone, Copy, Debug)]
pub struct CompileOptions {
    pub arg_int_only: bool,
}

/// Expands, checks, compiles, and links a parsed Lua AST into a standalone static ELF64 image.
///
/// Returns `Ok(None)` when the chunk does not qualify for native execution.
pub fn compile_ast_to_elf(ast: &mut Block) -> Result<Option<Vec<u8>>, String> {
    compile_ast_to_elf_with_opts(ast, CompileOptions::default())
}

/// Compiles `ast` with explicit compile-time specialization assumptions `opts`.
pub fn compile_ast_to_elf_with_opts(ast: &mut Block, opts: CompileOptions) -> Result<Option<Vec<u8>>, String> {
    expand::expand_literal_loads(ast);
    if gate::check_admissible(ast).is_err() {
        return Ok(None);
    }
    let mut hir = resolve::lower_to_hir(ast);
    let mut facts = types::analyze(&hir, opts.arg_int_only);
    for _ in 0..resolve_inline::MAX_INLINE_ROUNDS {
        if !resolve_inline::inline_small_calls(&mut hir, &facts) {
            break;
        }
        resolve_clean::flatten_do_blocks(&mut hir);
        resolve_clean::strip_dead_upvals_and_recompute(&mut hir);
        resolve_fold::run_fold_loop(&mut hir);
        resolve_clean::strip_dead_upvals_and_recompute(&mut hir);
        hir::assign_call_ids(&mut hir);
        facts = types::analyze(&hir, opts.arg_int_only);
    }
    let obj = codegen::compile_to_object(&hir, &facts)?;
    let elf = elf_link::link_elf64(&obj)?;
    Ok(Some(elf))
}

/// Expands, checks, compiles, and links a Lua source buffer into a standalone static ELF64 image.
///
/// Returns `Ok(None)` when the chunk does not qualify for native execution.
pub fn compile_lua_bytes_to_elf(source: &[u8]) -> Result<Option<Vec<u8>>, String> {
    compile_lua_bytes_to_elf_with_opts(source, CompileOptions::default())
}

/// Compiles `source` with explicit compile-time specialization assumptions `opts`.
pub fn compile_lua_bytes_to_elf_with_opts(source: &[u8], opts: CompileOptions) -> Result<Option<Vec<u8>>, String> {
    let mut ast = parse_chunk(source).map_err(|e| format!("{e:?}"))?;
    compile_ast_to_elf_with_opts(&mut ast, opts)
}

fn is_lua_int_or_non_num(s: &str) -> bool {
    let trimmed = s.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C'));
    if trimmed.is_empty() {
        return true;
    }
    let body = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    if !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit()) {
        return trimmed.parse::<i64>().is_ok_and(fits_i48);
    }
    let first = body.as_bytes().first().copied().unwrap_or(0);
    !first.is_ascii_digit() && first != b'.'
}

/// Attempts to execute a `.lua` script file directly via straight-line evaluation or an in-memory linked ELF image.
///
/// Returns `None` cleanly whenever fallback to the standard `quench-lua` engine is appropriate.
#[cold]
#[inline(never)]
pub fn try_exec_file(path: &str, tail_args: &[String]) -> Option<Result<ExitCode, String>> {
    let source = std::fs::read(path).ok()?;
    let mut ast = parse_chunk(&source).ok()?;
    if mini_eval::try_eval(&ast).is_some() {
        return Some(Ok(ExitCode::SUCCESS));
    }
    let arg_int_only = is_lua_int_or_non_num(path) && tail_args.iter().all(|s| is_lua_int_or_non_num(s));
    let elf = compile_ast_to_elf_with_opts(&mut ast, CompileOptions { arg_int_only }).ok()??;
    let err = exec::exec_elf_bytes(&elf, path, tail_args).expect_err("execveat only returns on failure");
    let _ = err;
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rt_bare_only_needs_lua_main() {
        let syms = elf_link::rt_undefined_symbols().expect("parse rt_bare object");
        assert_eq!(syms, vec!["lua_main".to_owned()]);
    }

    #[test]
    fn gate_rejects_trivial_and_unsupported_chunks() {
        assert!(compile_lua_bytes_to_elf(b"print('hi')\n").expect("parse ok").is_none());
        assert!(compile_lua_bytes_to_elf(b"local x = 0x8000000000000000\nfor i=1,2 do end\n").expect("parse ok").is_none());
        assert!(compile_lua_bytes_to_elf(b"local x = -9223372036854775807\nfor i=1,2 do end\n").expect("parse ok").is_none());
        assert!(compile_lua_bytes_to_elf(b"local t = setmetatable({}, {__len = function() return 1 end})\nfor i=1,2 do end\n").expect("parse ok").is_none());
        assert!(compile_lua_bytes_to_elf(b"::top::\nfor i=1,2 do goto top end\n").expect("parse ok").is_none());
    }

    #[test]
    fn native_exec_loops_arrays_closures_pcall_and_gc() {
        let src = br#"
local function make_acc(init)
    local x = init
    return function(d)
        x = x + d
        return x
    end
end
local acc = make_acc(10)
local arr = {}
local sum = 0
for i = 1, 2000 do
    arr[i] = i % 2 == 0
    local tmp = { a = i, b = "item_" .. tostring(i) }
    if arr[i] then
        sum = sum + tmp.a
    end
end
local ok, err = pcall(function() error("boom") end)
print(sum, acc(5), acc(7), ok, err, #arr)
"#;
        let elf = compile_lua_bytes_to_elf(src).expect("compile").expect("admissible");
        let (out, code) = run_elf_in_child(&elf);
        assert_eq!(code, 0);
        assert_eq!(out, "1001000\t15\t22\tfalse\tboom\t2000\n");
    }

    #[test]
    fn table_array_growth_migrates_hash_int_keys() {
        let src = br#"
local t = {}
t[258] = 99
t[300] = 42
for i = 1, 257 do
    t[i] = i
end
for i = 259, 299 do
    t[i] = i
end
print(t[1], t[258], t[300])
"#;
        let elf = compile_lua_bytes_to_elf(src).expect("compile").expect("admissible");
        let (out, code) = run_elf_in_child(&elf);
        assert_eq!(code, 0);
        assert_eq!(out, "1\t99\t42\n");
    }

    #[test]
    fn mini_eval_handles_straight_line_and_rejects_shadowing_or_loops() {
        let hi = parse_chunk(b"print(\"hi\")\n").expect("parse");
        assert_eq!(mini_eval::eval_to_vec(&hi).as_deref(), Some(&b"hi\n"[..]));
        let multi = parse_chunk(b"print(1, true, nil, \"a\" .. \"b\")\n").expect("parse");
        assert_eq!(mini_eval::eval_to_vec(&multi).as_deref(), Some(&b"1\ttrue\tnil\tab\n"[..]));
        let shadowed = parse_chunk(b"local print = 1; print(\"hi\")\n").expect("parse");
        assert!(mini_eval::eval_to_vec(&shadowed).is_none());
        let looped = parse_chunk(b"for i = 1, 2 do print(i) end\n").expect("parse");
        assert!(mini_eval::eval_to_vec(&looped).is_none());
    }

    #[test]
    fn static_module_specialization_and_missing_pcall() {
        let src = br#"
local __modules = {}
local __loaded = {}
local function require(name)
    local v = __loaded[name]
    if v == nil then
        local ld = __modules[name]
        if ld == nil then error("module not found: " .. tostring(name)) end
        v = ld()
        __loaded[name] = v
    end
    return v
end
__modules.helper = function() return { val = 7 } end
__modules.unused = function() error("unused ran") end
local sum = 0
for i = 1, 3 do
    sum = sum + require("helper").val
end
local ok, err = pcall(require, "missing")
print(sum, ok, err)
"#;
        let mut ast = parse_chunk(src).expect("parse");
        let hir = resolve::lower_to_hir(&ast);
        let facts = types::analyze(&hir, false);
        assert!(!facts.struct_shapes.is_empty());
        assert!(facts.func_reachable.iter().filter(|&&r| r).count() < hir.funcs.len());
        let elf = compile_ast_to_elf(&mut ast).expect("compile").expect("admissible");
        assert_eq!(run_elf_in_child(&elf), ("21\tfalse\tmodule not found: missing\n".to_owned(), 0));
    }

    #[test]
    fn fn_mask_indirect_call_preserves_structs() {
        let src = br#"
local function add_pair(p, d) return p.v + d.w end
local function mul_pair(p, d) return p.v * d.w end
local handlers = { { fn = add_pair }, { fn = mul_pair } }
local acc = 0
for i = 1, 10 do
    local pkt = { v = i }
    local data = { w = 2 }
    acc = acc + handlers[i % 2 + 1].fn(pkt, data)
end
print(acc)
"#;
        let mut ast = parse_chunk(src).expect("parse");
        let hir = resolve::lower_to_hir(&ast);
        let facts = types::analyze(&hir, false);
        assert!(facts.struct_shapes.len() >= 2);
        let elf = compile_ast_to_elf(&mut ast).expect("compile").expect("admissible");
        assert_eq!(run_elf_in_child(&elf), ("90\n".to_owned(), 0));
    }

    #[test]
    fn direct_method_with_upval_and_offset_hoist() {
        let src = br#"
local bias = 3
bias = bias + 1
local Obj = {}
Obj.__index = Obj
function Obj:score(x)
    return self.v + bias + x
end
local flags = {}
for i = 1, 20 do
    flags[i] = true
end
local cnt = 0
for i = 2, 20 do
    if flags[i - 1] then
        cnt = cnt + 1
        local k = i + i
        while k <= 20 do
            flags[k - 1] = false
            k = k + i
        end
    end
end
local o = setmetatable({ v = 10 }, Obj)
print(o:score(5), cnt)
"#;
        let elf = compile_lua_bytes_to_elf(src).expect("compile").expect("admissible");
        assert_eq!(run_elf_in_child(&elf), ("19\t8\n".to_owned(), 0));
    }

    #[test]
    fn argv_int_only_specialization_and_float_fallback() {
        assert!(is_lua_int_or_non_num("42") && is_lua_int_or_non_num("abc"));
        assert!(!is_lua_int_or_non_num("3.5") && !is_lua_int_or_non_num(".5"));
        let src = br#"
local n = tonumber(arg[1]) or 1
local sum = 0
for i = 1, 3 do
    sum = sum + n + i
end
print(n, sum)
"#;
        let opts_int = CompileOptions { arg_int_only: true };
        let elf_int = compile_lua_bytes_to_elf_with_opts(src, opts_int).expect("compile").expect("admissible");
        assert_eq!(run_elf_with_args(&elf_int, &["5"]), ("5\t21\n".to_owned(), 0));
        let opts_flt = CompileOptions { arg_int_only: false };
        let elf_flt = compile_lua_bytes_to_elf_with_opts(src, opts_flt).expect("compile").expect("admissible");
        assert_eq!(run_elf_with_args(&elf_flt, &["3.5"]), ("3.5\t16.5\n".to_owned(), 0));
    }

    #[test]
    fn arr_sized_val_and_bounds_fallback() {
        let src = br#"
local t = { n = 0 }
for i = 1, 4 do
    t[i] = i * 10
    t.n = t.n + 1
end
local p = { n = 4 }
for i = 1, 4 do
    p[i] = i * 100
end
p.n = 2
print(t[1], t[4], t.n, t[0], p[1], p[4], p.n)
"#;
        let elf = compile_lua_bytes_to_elf(src).expect("compile").expect("admissible");
        assert_eq!(run_elf_in_child(&elf), ("10\t40\t4\tnil\t100\t400\t2\n".to_owned(), 0));
    }

    #[test]
    fn kind_struct_methods_subclasses_gc_and_pic() {
        let src = br#"
local Base = { tag = "B", mul = 2 }
Base.__index = Base
function Base:calc(x)
    return self.v * self.mul + x + (self.extra or 0)
end
local function new_base(v, b)
    return setmetatable({ v = v, box = b }, Base)
end
local function new_sub(v, extra, b)
    return setmetatable({ v = v, extra = extra, box = b }, Base)
end
local seen = {}
local a = new_base(5, { 11 })
local b = new_sub(6, 10, { 22 })
seen[a] = 100
seen[b] = 200
local acc = 0
for i = 1, 20000 do
    local tmp = new_base(i % 7, { i })
    acc = acc + tmp:calc(1)
end
print(a:calc(3), b:calc(3), a.tag, b.extra, a.extra, seen[a], seen[b], a.box[1], b.box[1], acc)
"#;
        let elf = compile_lua_bytes_to_elf(src).expect("compile").expect("admissible");
        assert_eq!(
            run_elf_in_child(&elf),
            ("13\t25\tB\t10\tnil\t100\t200\t11\t22\t139996\n".to_owned(), 0)
        );
    }

    #[test]
    fn fixpoint_bottom_preserves_structs_sized_arrs_and_floats() {
        let src = br#"
local band, helper
local ok = false
band = function(a, b) return a & b end
helper = function(sz)
    local a = { n = sz }
    for i = start_idx(), sz do a[i] = i * 2 end
    return a
end
function run(n)
    local b = make_body(1.5, -2.5)
    step_body(b)
    local node = make_node(n)
    local sum = node.tag
    for i = start_idx(), node.vec.n do sum = sum + node.vec[i] end
    return b.x + b.y + b.vx + band(sum, 255)
end
function make_body(x, y) return { x = x, y = y, vx = -x * 0.5 } end
function step_body(b) b.x = b.x + 1.0; b.y = b.y - 0.5 end
function start_idx() return 1 end
function make_node(sz) return { tag = 1, vec = (sz and sz > 0) and helper(sz) or nil } end
print(run(3))
"#;
        let mut ast = parse_chunk(src).expect("parse");
        expand::expand_literal_loads(&mut ast);
        assert!(gate::check_admissible(&ast).is_ok());
        let hir = resolve::lower_to_hir(&ast);
        let facts = types::analyze(&hir, false);
        assert!(facts.site_sized_key.iter().any(Option::is_some));
        assert!(facts.struct_shapes.len() >= 2);
        assert!(facts.struct_shapes.iter().any(|s| s.fields.iter().any(|f| f.kind == abi::FIELD_F64)));
        let elf = compile_lua_bytes_to_elf(src).expect("compile").expect("admissible");
        assert_eq!(run_elf_in_child(&elf), ("11.75\n".to_owned(), 0));
    }

    #[test]
    fn site_scoped_new_and_upval_struct_types() {
        let src = br#"
local Body = {}
Body.__index = Body
function Body.new(x, y) return setmetatable({ x = x, y = y }, Body) end
function Body:step() self.x = self.x + 0.5 end
local System = {}
System.__index = System
function System.new() return setmetatable({ bodies = { Body.new(1.5, 2.5) } }, System) end
function System:run()
    local b = self.bodies[1]
    local fn = function() b:step(); return b.x + self.bodies[1].y end
    return fn()
end
print(System.new():run())
"#;
        let mut ast = parse_chunk(src).expect("parse");
        expand::expand_literal_loads(&mut ast);
        assert!(gate::check_admissible(&ast).is_ok());
        let hir = resolve::lower_to_hir(&ast);
        let facts = types::analyze(&hir, false);
        assert!(facts.struct_shapes.iter().any(|s| s.fields.iter().filter(|f| f.kind == abi::FIELD_F64).count() >= 2));
        let body_new = facts.call_mono_target.iter().flatten().find(|f| hir.funcs[f.0 as usize].params.len() == 2);
        let sys_new = facts.call_mono_target.iter().flatten().find(|f| hir.funcs[f.0 as usize].params.is_empty());
        assert!(body_new.is_some() && sys_new.is_some() && body_new != sys_new);
        let elf = compile_lua_bytes_to_elf(src).expect("compile").expect("admissible");
        assert_eq!(run_elf_in_child(&elf), ("4.5\n".to_owned(), 0));
    }

    #[test]
    fn hir_inlining_leaf_methods_and_closure_each() {
        let src = br#"
local band = function(a, b) return a & b end
local Box = {}
Box.__index = Box
function Box:swap(i, j) local t = self.v[i]; self.v[i] = self.v[j]; self.v[j] = t end
function Box:get_ok(i) return self.v[i] > 1 end
function Box:pop() local x = self.v[self.n]; self.n = self.n - 1; return x end
function Box:push(x) self.n = self.n + 1; self.v[self.n] = x end
function Box:move_top(x) if x < 0 then return 0 end; self:push(x + 1); return self.n end
function Box:each(fn) for i = 1, self.n do fn(self.v[i]) end end
local bx = setmetatable({ n = 3, v = { 2, 5, 1 } }, Box)
bx:swap(1, 3)
local total = 0
bx:each(function(x) total = total + x end)
local mv = bx:move_top(bx:pop())
local early = bx:move_top(-5)
local ok = 0
if bx:get_ok(3) then ok = band(mv, 15) end
print(bx.v[1], bx.v[3], total, mv, early, ok)
"#;
        let elf = compile_lua_bytes_to_elf(src).expect("compile").expect("admissible");
        assert_eq!(run_elf_in_child(&elf), ("1\t3\t8\t3\t0\t3\n".to_owned(), 0));
    }

    pub(super) fn run_elf_in_child(elf: &[u8]) -> (String, i32) {
        run_elf_with_args(elf, &[])
    }

    fn run_elf_with_args(elf: &[u8], args: &[&str]) -> (String, i32) {
        const PIPE_FD_COUNT: usize = 2;
        const CHILD_EXEC_ERR: i32 = 127;
        const READ_BUF_LEN: usize = 256;
        let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let mut fds = [0_i32; PIPE_FD_COUNT];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0);
        if pid == 0 {
            unsafe {
                libc::close(fds[0]);
                libc::dup2(fds[1], libc::STDOUT_FILENO);
                libc::close(fds[1]);
                let _ = exec::exec_elf_bytes(elf, "test.lua", &owned);
                libc::_exit(CHILD_EXEC_ERR);
            }
        }
        unsafe { libc::close(fds[1]) };
        let mut out = Vec::new();
        let mut buf = [0_u8; READ_BUF_LEN];
        loop {
            let n = unsafe { libc::read(fds[0], buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
        }
        unsafe { libc::close(fds[0]) };
        let mut status = 0_i32;
        unsafe { libc::waitpid(pid, &raw mut status, 0) };
        let code = if libc::WIFEXITED(status) { libc::WEXITSTATUS(status) } else { -1 };
        (String::from_utf8_lossy(&out).into_owned(), code)
    }
}

#[cfg(test)]
mod tests_5c;
#[cfg(test)]
mod tests_5d;
#[cfg(test)]
mod tests_5e;
