use crate::{Engine, ExecutionMode, Runtime, bytecode::Op, test_host::TestHost};

#[test]
fn a_rejected_construct_in_a_lazily_parsed_body_fails_at_load() {
    // A decorator admission leaves (an anonymous class's, a private key's) inside a function's
    // body is released with that body; its check finds it, so the program's load reports it
    // rather than the first call. A named class's decorators lower (`admit::decorated_class`).
    assert!(
        Engine::specialize_typescript(
            "function f() { const C = @dec class {}; return C; }\nf();",
            "lazy-decorator.cts"
        )
        .is_err()
    );
    assert!(
        Engine::specialize_typescript(
            "function f() { const g = () => { class Box { @log #hidden() {} } }; }",
            "lazy-arrow.cts"
        )
        .is_err()
    );
}

#[test]
fn declared_parameters_of_a_lazily_parsed_function_are_kept() {
    // `inner` is in a released body: its formals resolve against the program's top-level interface,
    // alias and `Map`, as the eager compile (forced by an enum in a body) resolves them.
    let body = "interface Shape { x: number }\ntype N = number;\nfunction outer() {\n  function inner(a: number, s: Shape, n: N, m: Map<string, number>) { return a; }\n  return inner;\n}\nouter();";
    let eager_source = format!("{body}\nfunction eager() {{ enum E {{ A }} return E.A; }}");
    let declared_of = |program: &crate::ResidualProgram| {
        (0..program.functions.len())
            .filter_map(|index| program.function_get(index))
            .find(|function| {
                function
                    .name
                    .is_some_and(|atom| program.atoms.get(atom as usize) == Some("inner"))
            })
            .map(|function| function.declared_parameters().to_vec())
    };
    let before = crate::compile::REPARSED_BODIES.with(std::cell::Cell::get);
    let lazy = Engine::specialize_typescript(body, "lazy-declared.cts").unwrap();
    let reparsed = crate::compile::REPARSED_BODIES.with(std::cell::Cell::get) - before;
    assert!(
        reparsed >= 2,
        "the program's bodies compile from their text parsed again"
    );
    let eager = Engine::specialize_typescript(&eager_source, "eager-declared.cts").unwrap();
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    let expected = vec![
        bit(V::Number),
        bit(V::Object) | bit(V::Function),
        bit(V::Number),
        bit(V::Object),
    ];
    assert_eq!(declared_of(&lazy).unwrap(), expected);
    assert_eq!(declared_of(&eager).unwrap(), expected);
}

#[test]
fn lazily_parsed_typed_bodies_run() {
    let lines = run_typescript(
        r#"
            function sum(xs: number[]): number { let t: number = 0; for (const x of xs) t += x; return t; }
            function outer(k: string): string { const join = (s: string): string => s + k; return join("!"); }
            function typed(p: { x: number }): number { const local: number = p.x * 2; return local; }
            console.log(String(sum([1, 2, 3])) + " " + outer("a") + " " + typed({ x: 4 }));
        "#,
    );
    assert_eq!(lines, vec!["6 !a 8"]);
}

fn run_typescript(source: &str) -> Vec<String> {
    let mut outputs = Vec::new();
    for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
        let program = Engine::specialize_typescript(source, "admitted.cts").unwrap();
        let host = TestHost::default();
        let view = host.clone();
        let mut runtime = Runtime::new(host);
        runtime.set_execution_mode(mode);
        runtime.execute(&program).unwrap();
        outputs.push(view.lines().join("|"));
    }
    assert_eq!(outputs[0], outputs[1]);
    outputs
        .swap_remove(0)
        .split('|')
        .map(str::to_owned)
        .collect()
}

#[test]
fn declarations_without_runtime_meaning_are_admitted() {
    let lines = run_typescript(
        r#"
            interface Point { x: number }
            type Alias = Point | string;
            declare const ambient: number;
            declare function external(): void;
            declare namespace Types { const t: number; }
            function pick(value: string): string;
            function pick(value: number): number;
            function pick(value: any) { return value; }
            abstract class Base {
                abstract area(): number;
                abstract readonly name: string;
                declare tag: string;
                [key: string]: unknown;
                describe() { return this.area(); }
            }
            class Square extends Base { name = "sq"; constructor(private side: number) { super(); } area(): number; area() { return this.side ** 2; } }
            function local() { interface Inner { y: number } type T = number; const v: T = 2; return v; }
            const box: { v?: number } = { v: 1 };
            let count: number | undefined = 1;
            (box as any).v = 2; box.v!++; count! += 4; (<number>count) *= 2;
            console.log([pick(1), pick("s"), new Square(3).describe(), local(), "tag" in new Square(1), box.v, count].join(" "));
        "#,
    );
    assert_eq!(lines, ["1 s 9 2 false 3 10"]);
}

#[test]
fn enums_namespaces_and_parameter_properties_have_their_runtime_meaning() {
    let lines = run_typescript(
        r#"
            enum E { A, B, C = A + 10, D = "d" }
            const enum Flags { X = 1 << 3, Y = X | 1 }
            function shadow(Flags: { Y: number }) { return Flags.Y; }
            enum Computed { Len = "abc".length, Next }
            enum E { Late = 20 }
            namespace N { export const k = 1; export function g() { return k + 1; } export namespace M { export enum Q { R } } }
            namespace N { export const k2 = 2; }
            namespace A.B.C { export const deep = "deep"; }
            class P { constructor(public x: number, protected readonly y = 2, z?: number) {} sum() { return this.x + this.y; } }
            class Q extends P { extra = 5; constructor(x: number, private w: string) { super(x); } }
            const q = new Q(1, "w");
            import alias = N.M;
            console.log([E.A, E[1], E.C, E[10], E.D, E.Late, E[20], Flags.Y, Computed.Len, Computed.Next, Computed[4]].join(" "));
            console.log([N.k, N.g(), N.M.Q.R, N.M.Q[0], N.k2, A.B.C.deep, alias.Q.R, shadow({ Y: 7 })].join(" "));
            console.log([new P(3).sum(), q.sum(), Object.keys(q).join()].join(" "));
        "#,
    );
    assert_eq!(
        lines,
        [
            "0 B 10 C d 20 Late 9 3 4 Next",
            "1 2 0 R 2 deep 0 7",
            "5 3 x,y,extra,w",
        ]
    );
}

#[test]
fn namespaces_nest_merge_and_export_as_typescript_defines_them() {
    let lines = run_typescript(
        r#"
            namespace Outer { export namespace Inner { export const x = 4; } }
            namespace Outer { export const y = Outer.Inner.x + 1; }
            namespace P.Q { export const r = "r"; const hidden = 1; export function s() { return hidden + 1; } }
            console.log([Outer.Inner.x, Outer.y, P.Q.r, P.Q.s()].join(" "));
        "#,
    );
    assert_eq!(lines, ["4 5 r 2"]);
}

#[test]
fn exported_namespaces_publish_on_their_module_binding() {
    let source = "export namespace Util { export const twice = (x: number) => x * 2; }\nconsole.log(Util.twice(4));";
    let program = Engine::specialize_typescript_module(source, "exported-namespace.mts").unwrap();
    let host = TestHost::default();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    runtime.execute(&program).unwrap();
    assert_eq!(&*view.lines(), &["8"]);
}

#[test]
fn import_aliases_export_assignments_and_scoped_aliases_run() {
    let lines = run_typescript(
        r#"
            const require = (name: string) => "got " + name;
            namespace Outer { export namespace Inner { export const v = 4; } }
            import mod = require("m");
            import alias = Outer.Inner;
            namespace Wrap { import local = Outer.Inner; export const seen = local.v + 1; }
            const module: any = { exports: {} };
            const value = 41;
            export = value + 1;
            console.log([mod, alias.v, Wrap.seen, module.exports].join(" "));
        "#,
    );
    assert_eq!(lines, ["got m 4 5 42"]);
}

#[test]
fn parameter_properties_assign_after_the_root_super_call() {
    let lines = run_typescript(
        r#"
            class Base { constructor(readonly a: number) {} }
            class Child extends Base { constructor(a: number, private b: string) { super(a * 2); } show() { return this.a + this.b; } }
            class Plain { constructor(public x = 1, protected y?: string) {} }
            console.log([new Child(2, "x").show(), new Plain().x, Object.keys(new Plain(3, "q")).join()].join(" "));
        "#,
    );
    assert_eq!(lines, ["4x 1 x,y"]);
}

fn check_the_declared_environment_is_kept_with_the_program() {
    assert!(
        Engine::specialize("const plain = 1;", "plain.cjs")
            .unwrap()
            .declared_types
            .is_none()
    );
}

fn assert_point_source(declared: &crate::bytecode::DeclaredTypes, source: &str) {
    let point = &declared.declared[0];
    assert_eq!(
        &source[point.start as usize..point.end as usize],
        "interface Point { x: number }"
    );
}

#[test]
fn the_declared_environment_is_kept_with_the_program() {
    use crate::bytecode::{DeclaredKind, EnumConstant};
    let source = "interface Point { x: number }\ntype Id = string;\nfunction f(a: string): void;\nfunction f(a: any) {}\nenum E { A = 2, B, C = \"c\" }\nabstract class K { abstract m(): void; }";
    let program = Engine::specialize_typescript(source, "declared.cts").unwrap();
    let bytes: crate::KeptBytes = std::rc::Rc::new(program.encode_trusted());
    let program = crate::ResidualProgram::decode_trusted(bytes).unwrap();
    let declared = program
        .declared_types
        .as_deref()
        .expect("a typed program keeps its declarations");
    let kinds: Vec<(DeclaredKind, Option<&str>)> = declared
        .declared
        .iter()
        .map(|entry| (entry.kind, entry.name.as_deref()))
        .collect();
    assert_eq!(
        kinds,
        [
            (DeclaredKind::Interface, Some("Point")),
            (DeclaredKind::TypeAlias, Some("Id")),
            (DeclaredKind::FunctionSignature, Some("f")),
            (DeclaredKind::Enum, Some("E")),
            (DeclaredKind::ClassMember, Some("m")),
        ]
    );
    assert_point_source(declared, source);
    assert_eq!(
        declared.enum_constant("E", "B"),
        Some(&EnumConstant::Number(3.0))
    );
    assert_eq!(
        declared.enum_constant("E", "C"),
        Some(&EnumConstant::String("c".into()))
    );
    check_the_declared_environment_is_kept_with_the_program();
}

#[test]
fn const_enum_reads_are_their_constants() {
    let lines = run_typescript(
        "const enum Dir { Up = 1, Down = Up * 2, Name = \"dir\" }\nconst read = () => Dir.Down + Dir[\"Up\"];\nconsole.log(read() + Dir.Name + read.toString().includes(\"Dir\"));",
    );
    assert_eq!(lines, ["3dirtrue"]);
}

/// The opcodes of the function named `name` in a compiled program.
fn function_ops(program: &crate::ResidualProgram, name: &str) -> Vec<Op> {
    let function = (0..program.functions.len())
        .filter_map(|index| program.function_get(index))
        .find(|function| {
            function
                .name
                .is_some_and(|atom| program.atoms.get(atom as usize) == Some(name))
        })
        .unwrap();
    function
        .instructions()
        .map(|instruction| instruction.op())
        .collect()
}

#[test]
fn plain_enum_reads_fold_to_their_constants() {
    let source = "function run() { enum Color { Red, Green = 5, Name = \"n\" } let total = 0; for (let i = 0; i < 3; i++) total += Color.Green; return total + Color.Name; }\nconsole.log(run());";
    let program = Engine::specialize_typescript(source, "plain-enum.cts").unwrap();
    assert!(!function_ops(&program, "run").contains(&Op::GetField));
    assert_eq!(run_typescript(source), ["15n"]);
}

#[test]
fn plain_enum_reads_stay_live_when_something_can_change_them() {
    let source = r#"
            function written() {
                enum Color { Red, Green = 5 }
                for (let i = 0; i < 2; i++) (Color as any).Green = i + 7;
                return Color.Green;
            }
            function passed() {
                enum Color { Green = 5 }
                const show = (value: any) => value.Green;
                let total = 0;
                for (let i = 0; i < 2; i++) total += show(Color) + Color.Green;
                return total;
            }
            console.log([written(), passed()].join(" "));
        "#;
    let control =
        "function w() { enum Color { Green = 5 } (Color as any).Green = 7; return Color.Green; }";
    let program = Engine::specialize_typescript(control, "written.cts").unwrap();
    assert!(function_ops(&program, "w").contains(&Op::GetField));
    assert_eq!(run_typescript(source), ["8 20"]);
}

#[test]
fn exported_import_aliases_and_default_decorated_classes_run() {
    let source = r#"
            function tag(c: any) { console.log("tag " + c.name); return c; }
            namespace Outer { export namespace Inner { export const v = 4; } }
            export import alias = Outer.Inner;
            @tag
            export default class Service { hi() { return "hi"; } }
            console.log([alias.v, new Service().hi()].join(" "));
        "#;
    let program = Engine::specialize_typescript_module(source, "exported-forms.mts").unwrap();
    let host = TestHost::default();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    runtime.execute(&program).unwrap();
    assert_eq!(&*view.lines(), &["tag Service", "4 hi"]);
}

#[test]
fn exported_plain_enums_stay_live() {
    let source =
        "export enum Color { Green = 5 }\n(Color as any).Green = 9;\nconsole.log(Color.Green);";
    let program = Engine::specialize_typescript_module(source, "exported-enum.mts").unwrap();
    let host = TestHost::default();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    runtime.execute(&program).unwrap();
    assert_eq!(&*view.lines(), &["9"]);
}

#[test]
fn decorators_have_typescripts_meaning_and_metadata() {
    let source = r#"
const log: string[] = [];
const meta: string[] = [];
const named = (v: any): string => Array.isArray(v) ? v.map(named).join("/") : v === undefined ? "u" : v.name;
(Reflect as any).metadata = (k: string, v: any) => (target: any, key?: any) => { meta.push(k + ":" + (key ?? "class") + ":" + named(v)); };
function tag(name: string) { log.push("eval " + name); return (target: any, key?: any, desc?: any) => { log.push("apply " + name + " " + String(key)); }; }
function sealed<T extends Function>(c: T): any { log.push("class " + c.name); return class extends (c as any) { extra = 1 }; }
function inject(token: string) { return (target: any, key: any, index: number) => { log.push("param " + token + " " + index + " " + String(key)); }; }
function upper(target: any, key: string, desc: PropertyDescriptor) { const f = desc.value; return { ...desc, value: function (this: any, ...a: any[]) { return String(f.apply(this, a)).toUpperCase(); } }; }
class Dep {}
interface Shape {}
@sealed
class Service {
    @tag("field") name: string = "svc";
    constructor(@inject("dep") private dep: Dep, count: number) {}
    @tag("a") @tag("b") method(x: number, s: Shape): string { return "hi " + x; }
    @upper greet(n: string) { return "hello " + n; }
    @tag("static") static make(): Service { return new Service(new Dep(), 1); }
}
const s = new Service(new Dep(), 2);
console.log([log.join(","), s.greet("x"), (s as any).extra, s.name, (s as any).dep instanceof Dep, meta.join(",")].join(" ; "));
"#;
    assert_eq!(run_typescript(source), vec![[
        "eval field,apply field name,eval a,eval b,apply b method,apply a method,eval static,apply static make,param dep 0 undefined,class Service",
        "HELLO X", "1", "svc", "true",
        "design:type:name:String,design:returntype:method:String,design:paramtypes:method:Number/Object,design:type:method:Function,\
design:returntype:greet:u,design:paramtypes:greet:String,design:type:greet:Function,\
design:returntype:make:Service,design:paramtypes:make:,design:type:make:Function,design:paramtypes:class:Dep/Number",
    ].join(" ; ")]);
}

#[test]
fn decorators_in_a_namespace_apply_members_then_the_class() {
    // A namespace's exported class is published on its object after its decorations; a
    // method's parameter decorators apply before its method decorators; an accessor and a
    // static field are decorated by key, instance members before statics, then the class.
    let source = r#"
const log: string[] = [];
function track(name: string) { return (target: any, key?: any, desc?: any) => { log.push(name + ":" + String(key)); }; }
function cls(name: string) { return (target: any) => { log.push(name + ":class"); }; }
namespace N {
    @cls("K") export class K {
        @track("m") m(@track("p") a: number) {}
        @track("acc") accessor v = 1;
        @track("f") static s = 1;
    }
}
console.log(log.join(","), typeof N.K, N.K.name);
"#;
    assert_eq!(
        run_typescript(source),
        vec!["p:m,m:m,acc:v,f:s,K:class function K".to_owned()]
    );
}

#[test]
fn decorated_computed_keys_evaluate_once_and_decorate_by_their_value() {
    // tsc's `[_a = k]`: the class evaluates each key once in its own order, and the decoration
    // receives the key's value, a symbol included. The expected lines are tsc + Node's.
    let source = r#"
const log: string[] = [];
const dec = (target: any, key: any) => { log.push(typeof target + ":" + String(key)); };
let calls = 0;
const key = (name: string) => { calls++; return name; };
const sym: unique symbol = Symbol("s");
class A { @dec [key("one")]() { return 1; } @dec static [sym]() { return 2; } }
class B { @dec [key("one")]() { return 3; } }
console.log(log.join(","), calls, (new A() as any).one(), A[sym](), (new B() as any).one());
"#;
    assert_eq!(
        run_typescript(source),
        vec!["object:one,function:Symbol(s),object:one 2 1 2 3".to_owned()]
    );
}

#[test]
fn anonymous_or_private_decorated_classes_still_need_a_runtime_meaning() {
    for source in [
        "const Box = @sealed class {}",
        "class Box { @log #hidden() {} }",
    ] {
        assert!(
            Engine::specialize_typescript(source, "decorated.cts").is_err(),
            "{source}"
        );
    }
}

#[test]
fn an_import_read_only_inside_a_function_is_a_value_import() {
    let source = r#"
import { read } from "./side.mjs";
import type { Shape } from "./shapes.mts";
function main(): Shape { return read(); }
main();
"#;
    let program = Engine::specialize_typescript_module(source, "nested-read.mts").unwrap();
    let locals: Vec<_> = program
        .module_imports()
        .iter()
        .map(|binding| binding.local.as_str())
        .collect();
    assert_eq!(locals, ["read"]);
}
