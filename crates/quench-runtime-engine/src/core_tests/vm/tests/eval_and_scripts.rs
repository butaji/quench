//! VM regressions: eval and scripts.

use super::*;

#[test]
fn script_directive_completion_survives_declarations_and_preserves_string_units() {
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source: "",
            name: "directive-completion.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize("", "directive-completion.js").unwrap(),
    ] {
        check_directive_completions(&program);
        check_directive_string_units(&program);
    }
}

fn check_directive_completions(program: &quench_runtime::ResidualProgram) {
    for (source, expected) in [
        ("'first'; const x=1;", Some("first")),
        ("'use strict'; let x;", Some("use strict")),
        ("'a'; 'b'; var x;", Some("b")),
        ("'first'; function f(){}", Some("first")),
        ("'first'; if(false){2}", None),
        ("'first'; ; debugger;", Some("first")),
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.execute(program).unwrap();
        let value = vm
            .eval_global_script_named(program, source, false, "directive-completion.js")
            .unwrap();
        match expected {
            Some(expected) => assert!(
                vm.core
                    .heap
                    .string(value)
                    .is_some_and(|text| text.host_string() == expected),
                "{source}"
            ),
            None => assert!(value.is_undefined(), "{source}"),
        }
    }
}

fn check_directive_string_units(program: &quench_runtime::ResidualProgram) {
    let mut vm = Vm::new(TestHost::default());
    vm.execute(program).unwrap();
    let value = vm
        .eval_global_script_named(
            program,
            r"'\ud800'; var x;",
            false,
            "directive-completion.js",
        )
        .unwrap();
    assert!(
        vm.core
            .heap
            .string(value)
            .is_some_and(|text| text.units().wide().as_ref() == [0xd800])
    );
}

#[test]
fn eval_comment_only_sources_take_the_empty_script_fast_path() {
    let source = r#"
if (eval('/* block comment */ // trailing comment') !== undefined) throw Error('comment completion');
if (eval('\uFEFF/* Unicode space */\u2028// line comment') !== undefined) throw Error('Unicode trivia');
if (eval('// line comment\u2028 11') !== 11) throw Error('line separator ended comment');
if (eval('/* comment */ 17') !== 17) throw Error('executable source was skipped');
let invalid = false;
try { eval('/* unterminated'); } catch (error) { invalid = error instanceof SyntaxError; }
if (!invalid) throw Error('unterminated comment accepted');
"#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "eval-comment-fast-path.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "eval-comment-fast-path.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

#[test]
fn static_block_eval_inherits_strictness_and_its_actual_super_home() {
    let source = r#"
class Base {static value=7;static get receiver(){return this.name}static set update(value){this.updated=value}}
class Derived extends Base {
 static #value=3;
 static {
  if(eval('super.value')!==7||eval('super.receiver')!=='Derived'||eval('this.#value')!==3)throw Error('static context');
  if((()=>eval('super.value'))()!==7)throw Error('arrow home');
  let invalid;try{(function(){eval('super.value')})()}catch(error){invalid=error.name}
  if(invalid!=='SyntaxError')throw Error('ordinary super accepted');
  if(!eval('new.target === undefined'))throw Error('static new.target');
  for(const source of ['typeof arguments','(()=>typeof arguments)()']){let error;try{eval(source)}catch(caught){error=caught.name}if(error!=='SyntaxError')throw Error('static arguments accepted')}
  if(eval('(function(){return typeof arguments})()')!=='object')throw Error('ordinary arguments lost');
  eval('super.update=9');if(this.updated!==9)throw Error('setter receiver');
  let strict;try{eval('quenchStaticUnbound=1')}catch(error){strict=error.name}
  if(strict!=='ReferenceError')throw Error('sloppy static eval');
  Object.defineProperty(this,'locked',{value:1});let locked;try{this.locked=2}catch(error){locked=error.name}
  if(locked!=='TypeError')throw Error('sloppy static write');
  var local=11;if(eval('local')!==11)throw Error('local missing');
 }
 static {if(typeof local!=='undefined')throw Error('static scopes merged')}
}
"#;
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let program = compile(source, "static-block-context.js").unwrap();
        Vm::new(TestHost::default()).execute(&program).unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-static-context-{}-{}",
            std::process::id(),
            program.specialized
        ));
        program.write_binary(&path).unwrap();
        let decoded = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
        Vm::new(TestHost::default()).execute(&decoded).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn anonymous_function_definitions_are_named_by_their_plan() {
    let source = r#"
      const arrow = () => 1;
      let expression = function () {};
      const { fallback = () => 2 } = {};
      const object = { method: () => 3, ['computed']: () => 4 };
      class Named { static field = () => 5; }
      const klass = class {};
      print([arrow.name, expression.name, fallback.name, object.method.name,
        object.computed.name, Named.field.name, klass.name].join(','));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "named-definitions.js").unwrap();
    program.compile_released();
    // Closures made straight into the named value are created with the name
    // (`inferred_name`); classes, computed keys and static field values are named at run time.
    for name in ["arrow", "expression", "fallback", "method"] {
        assert!(
            program.functions.iter().any(|function| {
                function
                    .inferred_name
                    .is_some_and(|atom| program.atoms[atom as usize] == *name)
            }),
            "{name} is named at closure creation"
        );
    }
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["arrow,expression,fallback,method,computed,field,klass"]
    );
}

#[test]
fn data_script_literals_are_built_from_their_source_text() {
    // The literal a data script declares is one template step reading the source; one whose
    // object literal semantics differ from JSON.parse (a `__proto__` key), or that is not the
    // whole value, keeps its syntax tree.
    let steps = |source: &str| {
        Engine::specialize(source, "data_steps.js")
            .unwrap()
            .literal_templates
    };
    let json_step = |source: &str| {
        steps(source).iter().any(|template| {
            matches!(
                template.as_ref(),
                [quench_runtime::bytecode::LiteralStep::Json(_)]
            )
        })
    };
    assert!(json_step(
        "/* data */ var d = [{\"a\": [1, 2]}, {\"b\": null}];"
    ));
    assert!(json_step("module.exports = {\"k\": {\"n\": [true]}}"));
    assert!(!json_step(
        "var d = {\"__proto__\": {\"a\": 1}, \"b\": [1]};"
    ));
    assert!(!json_step("var d = [[1], [2]][0];"));
    assert!(!json_step("var d = f([[1], [2]]);"));
}
