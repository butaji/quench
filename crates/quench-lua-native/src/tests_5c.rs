use crate::tests::run_elf_in_child;
use crate::abi::FIELD_F64;
use crate::hir::ProgramHir;
use crate::resolve::lower_to_hir;
use crate::types::analyze;
use crate::types_lattice::ProgramFacts;
use crate::{compile_lua_bytes_to_elf, expand};
use quench_lua::parser::parse_chunk;

fn analyze_src(src: &str) -> (ProgramHir, ProgramFacts) {
    let mut ast = parse_chunk(src.as_bytes()).expect("parse");
    expand::expand_literal_loads(&mut ast);
    let hir = lower_to_hir(&ast);
    let facts = analyze(&hir, false);
    (hir, facts)
}

fn find_str_id(hir: &ProgramHir, name: &[u8]) -> Option<u32> {
    hir.strings.iter().position(|s| s.as_slice() == name).map(|i| i as u32)
}

#[test]
fn struct_arr_struct_float_unboxed_and_no_alloc() {
    let src = r#"
local function make_inner(x, y)
    return { x = x, y = y }
end
local function make_outer(n)
    local items = {}
    for i = 1, n do
        items[i] = make_inner(i + 0.5, i + 0.25)
    end
    return { items = items, count = n }
end
local function sum_xy(outer, n)
    local acc = 0.0
    local items = outer.items
    for i = 1, n do
        local it = items[i]
        acc = acc + it.x + it.y
    end
    return acc
end
local o = make_outer(4)
print(sum_xy(o, 4))
"#;
    let (hir, facts) = analyze_src(src);
    let x_id = find_str_id(&hir, b"x").expect("string x");
    let has_f64_x = facts
        .struct_shapes
        .iter()
        .any(|s| s.fields.iter().any(|f| f.key.0 == x_id && f.kind == FIELD_F64));
    assert!(has_f64_x, "expected field x to have FIELD_F64 in {:?}", facts.struct_shapes);
    let sum_idx = hir
        .funcs
        .iter()
        .rposition(|f| f.params.len() == 2 && f.id.0 != 0)
        .expect("sum_xy func");
    assert!(!facts.func_may_alloc[sum_idx], "expected sum_xy to not allocate");

    let elf = compile_lua_bytes_to_elf(src.as_bytes()).expect("compile").expect("elf");
    let (out, code) = run_elf_in_child(&elf);
    assert_eq!(code, 0, "exit code {code}, out={out}");
    assert_eq!(out.trim(), "23.0");
}

#[test]
fn dead_unused_method_stays_unreachable_and_keeps_struct() {
    let src = r#"
local M = {}
M.__index = M
function M.new(x)
    return setmetatable({ x = x }, M)
end
function M:get()
    return self.x
end
function M:unused_dynamic(other, k)
    setmetatable(other, {})
    other[k] = 1
    return getmetatable(other)
end
local a = M.new(42)
print(a:get())
"#;
    let (hir, facts) = analyze_src(src);
    let dead_idx = hir
        .funcs
        .iter()
        .position(|f| f.params.len() == 3)
        .expect("unused_dynamic func");
    assert!(!facts.func_reachable[dead_idx], "dead method must stay unreachable");
    assert!(!facts.struct_shapes.is_empty(), "dead method must not block struct promotion");

    let elf = compile_lua_bytes_to_elf(src.as_bytes()).expect("compile").expect("elf");
    let (out, code) = run_elf_in_child(&elf);
    assert_eq!(code, 0, "exit code {code}, out={out}");
    assert_eq!(out.trim(), "42");
}

#[test]
fn fast_eq_shared_struct_field_and_nil_index_pcall() {
    let src = r#"
local function make_a(v, extra)
    return { val = v, a_extra = extra }
end
local function make_b(v, extra)
    return { val = v, b_extra = extra }
end
local function bump(o, d)
    if o ~= nil then
        local cur = o.val
        o.val = cur + d
        return o.val
    end
    return -1
end
local a = make_a(10, 1)
local b = make_b(20, 2)
local a2 = make_a(10, 1)
local same_ref = (a == a)
local diff_ref = (a == a2)
local nil_eq = (a == nil)
local nil_ne = (a ~= nil)
local sum = 0
for i = 1, 4 do
    local obj = (i % 2 == 0) and a or b
    sum = sum + bump(obj, i)
end
local ok_nil = pcall(function()
    local x = nil
    if false then x = a end
    return x.val
end)
print(same_ref, diff_ref, nil_eq, nil_ne, sum, bump(nil, 5), ok_nil)
"#;
    let (_hir, facts) = analyze_src(src);
    assert!(
        facts.struct_shapes.len() >= 2,
        "expected >= 2 struct shapes, got {}",
        facts.struct_shapes.len()
    );
    assert!(
        facts.shared_struct_field.iter().any(Option::is_some),
        "expected at least one shared_struct_field entry"
    );

    let elf = compile_lua_bytes_to_elf(src.as_bytes()).expect("compile").expect("elf");
    let (out, code) = run_elf_in_child(&elf);
    assert_eq!(code, 0, "exit code {code}, out={out}");
    assert_eq!(out.trim(), "true\tfalse\tfalse\ttrue\t73\t-1\tfalse");
}
