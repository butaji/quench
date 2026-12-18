use crate::abi::FIELD_I64_OPT;
use crate::compile_lua_bytes_to_elf;
use crate::expand;
use crate::hir::ProgramHir;
use crate::resolve::lower_to_hir;
use crate::tests::run_elf_in_child;
use crate::types::analyze;
use crate::types_lattice::ProgramFacts;
use quench_lua::parser::parse_chunk;

fn analyze_src(src: &str) -> (ProgramHir, ProgramFacts) {
    let mut ast = parse_chunk(src.as_bytes()).expect("parse");
    expand::expand_literal_loads(&mut ast);
    let hir = lower_to_hir(&ast);
    let facts = analyze(&hir, false);
    (hir, facts)
}

#[test]
fn immix_gc_conservative_stack_and_large_objects() {
    let src = r#"
local keep = {}
local function make_closure(x)
    return function() return x end
end
local c1 = make_closure(42)
local c2 = make_closure(99)
local s_obj = { a = 1, b = 2 }
for i = 1, 400 do
    local trash = {}
    for j = 1, 40 do
        trash[j] = { x = i, y = j }
    end
    if i % 20 == 0 then
        keep[#keep + 1] = { id = i, ref = trash[1] }
    end
end
local big = {}
for i = 1, 2000 do
    big[i] = i * 2
end
for i = 1, 200 do
    local tmp_big = {}
    for j = 1, 1500 do
        tmp_big[j] = j
    end
end
print(c1(), c2(), s_obj.a + s_obj.b, #keep, keep[20].id, big[1], big[2000])
"#;
    let elf = compile_lua_bytes_to_elf(src.as_bytes()).expect("compile").expect("elf");
    let (out, code) = run_elf_in_child(&elf);
    assert_eq!(code, 0, "stdout={out}");
    assert_eq!(out, "42\t99\t3\t20\t400\t2\t4000\n");
}

#[test]
fn generic_for_in_pairs_under_gc_pressure() {
    let src = r#"
local tbl = {}
for i = 1, 100 do
    tbl["k" .. i] = i
end
local sum = 0
for k, v in pairs(tbl) do
    local junk = {}
    for j = 1, 30 do
        junk[j] = { k = k, v = v }
    end
    sum = sum + v
end
print(sum)
"#;
    let elf = compile_lua_bytes_to_elf(src.as_bytes()).expect("compile").expect("elf");
    let (out, code) = run_elf_in_child(&elf);
    assert_eq!(code, 0, "stdout={out}");
    assert_eq!(out, "5050\n");
}

#[test]
fn post_ctor_field_i64_opt_semantics_and_layout() {
    let src = r#"
local Counter = {}
Counter.__index = Counter
function Counter.new()
    return setmetatable({ tag = 7 }, Counter)
end
function Counter:run()
    local before = (self.count == nil)
    local truthy_before = self.count and true or false
    self.count = 0
    for i = 1, 50 do
        self.count = self.count + 1
    end
    local mid = self.count
    local non_nil_mid = (self.count ~= nil)
    local truthy_mid = self.count and true or false
    local sum_mid = self.count + 10
    self.count = nil
    local after_nil = (self.count == nil)
    local truthy_after = self.count and true or false
    return before, truthy_before, mid, non_nil_mid, truthy_mid, sum_mid, after_nil, truthy_after
end
local c = Counter.new()
local a, b, d, e, f, g, h, k = c:run()
print(a, b, d, e, f, g, h, k)
"#;
    let (hir, facts) = analyze_src(src);
    let count_id = hir.strings.iter().position(|s| s.as_slice() == b"count").unwrap() as u32;
    let has_opt = facts.struct_shapes.iter().any(|sh| {
        sh.fields.iter().any(|fi| fi.key.0 == count_id && fi.kind == FIELD_I64_OPT)
    });
    assert!(has_opt, "expected FIELD_I64_OPT for post-ctor count field: {:?}", facts.struct_shapes);
    let elf = compile_lua_bytes_to_elf(src.as_bytes()).expect("compile").expect("elf");
    let (out, code) = run_elf_in_child(&elf);
    assert_eq!(code, 0, "stdout={out}");
    assert_eq!(out, "true\tfalse\t50\ttrue\ttrue\t60\ttrue\tfalse\n");
}
