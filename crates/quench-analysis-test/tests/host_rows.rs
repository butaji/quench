//! Closed host rows follow declared identities, including through aliases.

use quench_runtime::staged::abstract_frame::{AbstractFrame, Effect, Slot};
use quench_runtime::staged::abstract_host::Input;
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::host_rows::{HostRow, NumberParser, ParsedNumber};
use quench_runtime::staged::{self, DecodeContext, abstract_program};
use quench_runtime::{Engine, Host, HostFunctionDescriptor};

struct Writer;

static PARSER: NumberParser = NumberParser::Literal(|text| text.trim().parse().ok().map(ParsedNumber::Int));

impl Host for Writer {
    fn write_line(&mut self, _: &str) {
        panic!("analysis executed a host callback");
    }
    fn clock_millis(&mut self) -> f64 {
        unreachable!()
    }
    fn script_arguments(&self) -> Option<&'static str> {
        Some("args")
    }
    fn function_count(&self) -> usize {
        3
    }
    fn function_descriptor(&self, index: usize) -> Option<HostFunctionDescriptor> {
        let name = *["send", "parse", "attach"].get(index)?;
        Some(HostFunctionDescriptor {
            name,
            length: 1,
            global: Some(name),
        })
    }
    fn function_row(&self, index: usize) -> Option<HostRow> {
        [
            HostRow::AsciiLine,
            HostRow::ParseNumber(&PARSER),
            HostRow::SetDescriptor { index: "delegate" },
        ]
        .get(index)
        .copied()
    }
}

fn effects(source: &str, mut stage: Abstract) -> Vec<Effect> {
    let program = Engine::specialize(source, "bare.js").unwrap();
    let constants = |index| staged::Constant::from_pool(&program, index);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(&program)
    };
    let mut entry = AbstractFrame::new(usize::from(program.function(0).registers), Slot::ANY);
    entry.slots.fill(Slot::ANY);
    let results = abstract_program::solve(&mut stage, &program, context, (0, entry));
    results
        .iter()
        .flatten()
        .flat_map(|function| function.before.iter().flatten())
        .filter_map(|row| row.effect)
        .collect()
}

fn lines(source: &str) -> usize {
    effects(source, Abstract::bare_host(&Writer, "root"))
        .iter()
        .filter(|effect| matches!(effect, Effect::Line))
        .count()
}

#[test]
fn a_declared_writer_keeps_its_row_through_an_alias() {
    assert_eq!(lines("var f = root.send; f('hi');"), 1);
    assert_eq!(lines("root.send('hi');"), 1);
}

#[test]
fn a_line_requires_its_declared_argument_shape() {
    for source in [
        "root.send();",
        "root.send('a','b');",
        "root.send(3);",
        "root.send('é');",
    ] {
        assert_eq!(lines(source), 0, "{source}");
    }
}

#[test]
fn neither_a_replacement_nor_another_realms_writer_has_the_declared_identity() {
    assert_eq!(lines("root.send = function(x){}; root.send('hi');"), 0);
    assert_eq!(lines("console.log('hi');"), 0);
}

fn inputs(source: &str, stage: Abstract) -> Vec<Input> {
    effects(source, stage)
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Input(input) => Some(input),
            _ => None,
        })
        .collect()
}

#[test]
fn argument_layout_is_bound_to_the_declaring_host() {
    let script = Abstract::bare_host(&Writer, "root");
    let reads = inputs("var a = root.args; a[1]; a[2];", script);
    assert!(
        matches!(
            reads.as_slice(),
            [Input::FixedArgument(2), Input::FixedArgument(3)]
        ),
        "{reads:?}"
    );
    let mut node = Abstract::default();
    node.close_host(["process".to_owned()]);
    let reads = inputs("var a = process.argv; a.length; a[2];", node);
    assert!(
        matches!(reads.as_slice(), [Input::Count, Input::Argument(_)]),
        "{reads:?}"
    );
}

#[test]
fn path_and_modified_arguments_do_not_read_the_process_input() {
    for source in [
        "root.args[0];",
        "root.args[-1];",
        "root.args[1.5];",
        "var a = root.args; a[1] = 'changed'; root.args[1];",
        "var a = root.args; a[root.unknown] = 'changed'; root.args[1];",
    ] {
        let reads = inputs(source, Abstract::bare_host(&Writer, "root"));
        assert!(reads.is_empty(), "{source} {reads:?}");
    }
}

fn constants(source: &str) -> Vec<quench_runtime::Value> {
    effects(source, Abstract::bare_host(&Writer, "root"))
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Constant(value) => Some(value),
            _ => None,
        })
        .collect()
}

#[test]
fn pure_calls_leave_only_their_immediate_result() {
    let values = constants("var p = root.parse; p(' 42 '); p('bad');");
    assert_eq!(values.len(), 2);
    assert_eq!(values[0].as_int(), Some(42));
    assert!(values[1].is_undefined());
}

#[test]
fn conversion_requires_a_proven_grammar_shape_and_exact_representation() {
    for source in [
        "root.parse(root.args[1]);",
        "root.parse('9007199254740993');",
        "root.parse('1', 16);",
        "root.parse();",
        "root.parse = function(s){return 2}; root.parse('1');",
    ] {
        assert!(constants(source).is_empty(), "{source}");
    }
}

#[test]
fn text_edges_require_proven_primitives_and_preserve_operand_order() {
    use quench_runtime::staged::abstract_frame::TextPart::{Number, Text};

    let stage = || Abstract::bare_host(&Writer, "root");
    let rows = effects(
        "var input = root.args[1]; root.send('v=' + input); root.send(+input + 'x');",
        stage(),
    );
    assert!(rows.iter().any(|e| matches!(e, Effect::TextNumber(_))));
    assert!(
        rows.iter()
            .any(|e| matches!(e, Effect::Concatenate([Text(_), Text(_)])))
    );
    assert!(
        rows.iter()
            .any(|e| matches!(e, Effect::Concatenate([Number(_), Text(_)])))
    );
    for expression in ["'x' + {}", "+{}", "root.args[1] + 1"] {
        let rows = effects(&format!("root.send({expression});"), stage());
        assert!(
            !rows
                .iter()
                .any(|e| matches!(e, Effect::TextNumber(_) | Effect::Concatenate(_))),
            "{expression}"
        );
    }
}

fn installs(source: &str) -> usize {
    effects(source, Abstract::bare_host(&Writer, "root"))
        .iter()
        .filter(|effect| matches!(effect, Effect::Alias(_)))
        .count()
}

#[test]
fn only_a_plain_immutable_table_redirect_is_a_static_link() {
    assert_eq!(installs("var x={}, p={}; root.attach(x, {delegate:p});"), 1);
    for source in [
        "var x={}; root.attach(x, {delegate:x});",
        "var x={}; root.attach(x, {delegate:function(){}});",
        "var x={}, p={}; root.attach(x, {delegate:p, other:1});",
        "var x={}, p={}; root.attach(x, {unknown:p});",
        "var x={}, p={}, d={delegate:p}; root.attach(x, d); d.delegate={};",
        "var x={}, p={}, d={delegate:p}; root.attach(x, d); d.other=1;",
    ] {
        assert_eq!(installs(source), 0, "{source}");
    }
}

fn scalar_returns(source: &str) -> bool {
    let program = Engine::specialize(source, "returns.js").unwrap();
    let constants = |index| staged::Constant::from_pool(&program, index);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(&program)
    };
    let mut stage = Abstract::bare_host(&Writer, "root");
    let mut entry = AbstractFrame::new(usize::from(program.function(0).registers), Slot::ANY);
    entry.slots.fill(Slot::ANY);
    let solved = abstract_program::project(&mut stage, &program, context, (0, entry));
    assert!(solved[1].is_some());
    stage.unobserved_return_count(1)
}

#[test]
fn only_reachable_scalar_calls_can_discard_return_counts() {
    assert!(scalar_returns("function f(){ root.send('ok') } f();"));
    assert!(scalar_returns(
        "function f(){return 1} function dead(){root.opaque()} f();"
    ));
    assert!(!scalar_returns(
        "function f(){return 1} f(); root.opaque();"
    ));
    assert!(!scalar_returns("function f(){root.opaque()} f();"));
}

#[test]
fn trailing_results_keep_the_prefix_and_distinguish_absence_from_nil() {
    use quench_runtime::staged::host_rows::trailing_returns;
    let args = [Some(7), None];
    let extra = [Some(9), None];
    assert_eq!(trailing_returns(&[], 1, &extra), None);
    assert_eq!(
        trailing_returns(&args, 0, &extra),
        Some((&args[..1], &[][..]))
    );
    assert_eq!(trailing_returns(&args, 1, &[]), Some((&args[..], &[][..])));
    assert_eq!(
        trailing_returns(&args, 3, &extra),
        Some((&args[..], &extra[..]))
    );
}

fn node_effects(source: &str) -> Vec<Effect> {
    let mut stage = Abstract::default();
    stage.close_host(["process".to_owned(), "Array".to_owned(), "unknown".to_owned()]);
    effects(source, stage)
}

#[test]
fn a_dense_copy_reads_the_original_input_at_the_proven_offset() {
    let facts = node_effects("const a=process.argv; a[2]; const b=a.slice(3,6); b[0]; b[2]; b[3];");
    let inputs: Vec<_> = facts
        .iter()
        .filter_map(|effect| match effect {
            Effect::Input(input) => Some(*input),
            _ => None,
        })
        .collect();
    assert!(facts.iter().any(|effect| matches!(effect, Effect::Virtual)));
    assert!(
        matches!(
            inputs.as_slice(),
            [
                Input::Argument(_),
                Input::FixedArgument(3),
                Input::FixedArgument(5)
            ]
        ),
        "{inputs:?}"
    );
}

#[test]
fn an_escaping_copy_does_not_release_the_input() {
    let facts = node_effects("const a=process.argv; a[2]; unknown(a.slice(3));");
    assert!(
        facts
            .iter()
            .any(|e| matches!(e, Effect::Input(Input::Argument(_))))
    );
    assert!(!facts.iter().any(|e| matches!(e, Effect::Virtual)));
}

#[test]
fn a_slice_proof_depends_on_both_arrays_and_the_species_chain() {
    for source in [
        "const a=process.argv; a.slice(2); a[3]='new';",
        "const a=process.argv; a.slice(2); a.length=2;",
        "const a=process.argv; a.slice(2); a.constructor=unknown;",
        "const a=process.argv; a.slice(2); Array.prototype.constructor=unknown;",
        "const a=process.argv; a.slice(2); Array.prototype.slice=unknown;",
        "const a=process.argv; a.slice(2); Array[unknown]=unknown;",
        "const b=process.argv.slice(2); b[0]; b[0]='new';",
        "process.argv.slice(-1);",
        "process.argv.slice(unknown);",
        "process.argv.slice(1,{});",
    ] {
        assert!(
            !node_effects(source)
                .iter()
                .any(|e| matches!(e, Effect::Virtual)),
            "{source}"
        );
    }
}

#[test]
fn default_conversion_preserves_numbers_and_ignores_an_absent_radix() {
    let rows = effects("root.parse(17); root.parse('2', null);", Abstract::bare_host(&Writer, "root"));
    assert!(rows.iter().any(|row| matches!(row, Effect::Alias(_))));
    assert!(rows.iter().any(|row| matches!(row, Effect::Constant(n) if n.as_int() == Some(2))));
}

#[test]
fn one_literal_can_distinguish_two_results() {
    for input in ["x ? '1' : '2'", "x ? '1' : y ? '01' : '2'", "x ? '1' : y ? '02' : '2'"] {
        let source = format!("var x = root.args[1], y = root.args[2]; root.parse({input});");
        let rows = effects(&source, Abstract::bare_host(&Writer, "root"));
        let choice = rows.iter().find_map(|effect| match effect {
            Effect::Choice(choice) => Some(choice),
            _ => None,
        }).unwrap_or_else(|| panic!("{input}"));
        let mut values = choice.results.map(|n| n.as_int().unwrap());
        values.sort_unstable();
        assert_eq!(values, [1, 2]);
    }
}

#[test]
fn a_choice_requires_complete_coverage_and_one_machine_representation() {
    for input in [
        "x ? '1' : y",
        "x ? '1' : '9007199254740993'",
        "x ? '1' : y ? '2' : '3'",
    ] {
        let source = format!("var x = root.args[1], y = root.args[2]; root.parse({input});");
        let rows = effects(&source, Abstract::bare_host(&Writer, "root"));
        assert!(!rows.iter().any(|row| matches!(row, Effect::Choice(_) | Effect::Constant(_))), "{input}");
    }
}

#[test]
fn a_failed_conversion_can_share_an_optional_integer() {
    use quench_runtime::staged::closed_numbers::NumberHeld;
    for input in ["x ? '1' : 'bad'", "x ? 'bad' : '0'", "x ? '-2147483648' : 'bad'"] {
        let source = format!("var x = root.args[1]; root.parse({input});");
        let rows = effects(&source, Abstract::bare_host(&Writer, "root"));
        let choice = rows.iter().find_map(|effect| match effect {
            Effect::Choice(choice) => Some(choice),
            _ => None,
        }).unwrap_or_else(|| panic!("{input}"));
        assert_eq!(choice.held, NumberHeld::Optional);
        assert!(choice.results.iter().any(|value| value.is_undefined()));
        assert!(choice.results.iter().any(|value| value.as_int().is_some()));
    }
}

#[test]
fn optional_numbers_do_not_decide_equality_by_their_tags() {
    let source = "
        var a = root.parse(root.args[1] ? '0' : 'bad');
        var b = root.parse(root.args[2] ? '0' : 'bad');
        if (a === b) root.send('same'); else root.send('different');
    ";
    assert_eq!(lines(source), 2);
}

#[test]
fn a_missing_row_is_not_proof_of_a_missing_global() {
    let source = "if (root.unknown) root.send('yes'); else root.send('no');";
    assert_eq!(lines(source), 2);
}

fn bound_site() -> staged::Invocation {
    staged::Invocation {
        callee: staged::Callee::Register(0),
        receiver: staged::Receiver::Register(1),
        arguments: staged::Arguments::Window { first: 2, count: 2 },
        result: 4,
        returns: false,
        forwards: false,
    }
}

#[test]
fn bound_effects_are_ordered_and_a_different_site_cannot_run_them() {
    use staged::call_native::Binding;
    use std::ops::ControlFlow;
    let site = bound_site();
    let line = || Binding::<_, _, ()>::line(site, vec![("number", 8), ("text", 13)], "space", "end");
    let mut other = site;
    other.result += 1;
    assert!(line().invoke(&other, |_, _| panic!("wrong site")).is_none());
    let mut seen = Vec::new();
    let result = line().invoke(&site, |target, args| {
        seen.push((target, args.to_vec()));
        None
    });
    assert_eq!(result, Some(ControlFlow::Continue(None)));
    assert_eq!(seen, [("number", vec![8]), ("space", vec![]), ("text", vec![13]), ("end", vec![])]);
}

#[test]
fn bound_results_distinguish_missing_values_receivers_and_nonreturning_calls() {
    use staged::call_native::{Binding, ResultHome};
    use std::ops::ControlFlow;
    let site = bound_site();
    let run = |home, value| {
        Binding::new(site, 7, vec![9, 11], home).invoke(&site, |target, args| {
            assert_eq!((target, args), (7, &[9, 11][..]));
            value
        })
    };
    assert_eq!(run(ResultHome::Returned(Some(())), None), None);
    assert_eq!(run(ResultHome::Returned(Some(())), Some(42)), Some(ControlFlow::Continue(Some((42, ())))));
    assert_eq!(run(ResultHome::Receiver(17, ()), Some(42)), Some(ControlFlow::Continue(Some((17, ())))));
    assert_eq!(run(ResultHome::Diverges, None), Some(ControlFlow::Break(())));
}
