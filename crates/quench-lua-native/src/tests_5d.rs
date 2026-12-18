use crate::abi::FIELD_I64;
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

fn find_str_id(hir: &ProgramHir, name: &[u8]) -> Option<u32> {
    hir.strings.iter().position(|s| s.as_slice() == name).map(|i| i as u32)
}

#[test]
fn quiescence_deep_call_chain_and_shared_struct_fields() {
    let src = r#"
local Packet = {}
Packet.__index = Packet
function Packet.new(val, tag)
    return setmetatable({ val = val, tag = tag }, Packet)
end
local Task = {}
Task.__index = Task
function Task.new(val, prio, fn)
    return setmetatable({ val = val, prio = prio, fn = fn }, Task)
end
function Task:run(pkt)
    return self.fn(pkt, self)
end
local function hop3(t, p) return t:run(p) end
local function hop2(t, p) return hop3(t, p) end
local function hop1(t, p) return hop2(t, p) end
local function make_worker(add_n)
    return function(p, t)
        p.val = p.val + add_n
        t.val = t.val + 1
        return p.val + t.val
    end
end
local p = Packet.new(10, 1)
local t = Task.new(20, 2, make_worker(5))
local acc = 0
for _ = 1, 4 do
    local x = (_ % 2 == 0) and p or t
    x.val = x.val + 1
    acc = acc + hop1(t, p)
end
print(acc, p.val, t.val)
"#;
    let (hir, facts) = analyze_src(src);
    let tag_id = find_str_id(&hir, b"tag").expect("tag");
    let prio_id = find_str_id(&hir, b"prio").expect("prio");
    let val_id = find_str_id(&hir, b"val").expect("val");
    let has_distinct_pkt = facts.struct_shapes.iter().any(|s| {
        s.fields.iter().any(|f| f.key.0 == tag_id) && !s.fields.iter().any(|f| f.key.0 == prio_id)
    });
    let has_distinct_task = facts.struct_shapes.iter().any(|s| {
        s.fields.iter().any(|f| f.key.0 == prio_id) && !s.fields.iter().any(|f| f.key.0 == tag_id)
    });
    assert!(has_distinct_pkt && has_distinct_task, "shapes merged: {:?}", facts.struct_shapes);
    assert!(
        facts.shared_struct_field[val_id as usize].is_some(),
        "expected shared_struct_field for val"
    );

    let elf = compile_lua_bytes_to_elf(src.as_bytes()).expect("compile").expect("elf");
    let (out, code) = run_elf_in_child(&elf);
    assert_eq!(code, 0, "exit code {code}, out={out}");
    assert_eq!(out.trim(), "190\t32\t26");
}

#[test]
fn math_abs_max_and_and_narrowing_sized_arr() {
    let src = r#"
local max, abs = math.max, math.abs
local function alloc_array(n)
    local t = {}
    t.n = n
    return t
end
local Vec = {}
Vec.__index = Vec
function Vec.new(size)
    local obj = {
        storage = (size and size > 0) and alloc_array(size) or nil,
        idx = 1,
    }
    return setmetatable(obj, Vec)
end
function Vec:put(i, v)
    if self.storage == nil then
        self.storage = alloc_array(max(i, 10))
    end
    self.storage[i] = v
end
local Ball = {}
Ball.__index = Ball
function Ball.new(xv)
    return setmetatable({ x_vel = xv }, Ball)
end
function Ball:flip()
    self.x_vel = 0 - abs(self.x_vel)
    return self.x_vel
end
local v = Vec.new(0)
v:put(3, 99)
local b = Ball.new(17)
print(v.storage[3], v.storage.n, b:flip())
"#;
    let (hir, facts) = analyze_src(src);
    assert!(
        facts.site_sized_key.iter().any(Option::is_some),
        "expected SizedArr promotion via max/and narrowing"
    );
    let xvel_id = find_str_id(&hir, b"x_vel").expect("x_vel");
    let has_i64_xvel = facts
        .struct_shapes
        .iter()
        .any(|s| s.fields.iter().any(|f| f.key.0 == xvel_id && f.kind == FIELD_I64));
    assert!(has_i64_xvel, "expected x_vel FIELD_I64 in {:?}", facts.struct_shapes);

    let elf = compile_lua_bytes_to_elf(src.as_bytes()).expect("compile").expect("elf");
    let (out, code) = run_elf_in_child(&elf);
    assert_eq!(code, 0, "exit code {code}, out={out}");
    assert_eq!(out.trim(), "99\t10\t-17");
}

#[test]
fn non_alloc_loop_in_allocating_func_and_gc_reuse() {
    let src = r#"
local function run()
    local items = {}
    for i = 1, 8 do
        items[i] = { x = i * 1.5, y = i * 0.5 }
    end
    local acc = 0.0
    for _ = 1, 50 do
        for i = 1, 8 do
            local it = items[i]
            local next_x = it.x + it.y
            acc = acc + next_x
        end
    end
    local total = 0
    for _ = 1, 400 do
        local flags = {}
        for i = 1, 500 do
            flags[i] = (i % 2 == 0)
        end
        if flags[500] and not flags[499] then
            total = total + 1
        end
    end
    return acc + total
end
print(run())
"#;
    let elf = compile_lua_bytes_to_elf(src.as_bytes()).expect("compile").expect("elf");
    let (out, code) = run_elf_in_child(&elf);
    assert_eq!(code, 0, "exit code {code}, out={out}");
    assert_eq!(out.trim(), "4000.0");
}
