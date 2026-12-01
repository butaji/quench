#[allow(unused_imports)]
use crate::ext_traits::*;

use super::*;
use cranelift_codegen::ir::condcodes::FloatCC;
use quench_runtime::value::EXACT_I64_TRUNCATION_LIMIT;
#[path = "tests/calls_and_callbacks.rs"]
mod calls_and_callbacks;
#[path = "tests/capture_entries.rs"]
mod capture_entries;
#[path = "tests/comparisons_and_numbers.rs"]
mod comparisons_and_numbers;

fn assert_entry_projection_admitted(
    source: &str,
    program: &ResidualProgram,
    caller: usize,
    unit: &super::super::lane_unit::Unit,
    header: usize,
    captures: usize,
) {
    let (function, addresses) = lower_capture_loop(&program, caller, &unit, header);
    let cfg = cranelift_codegen::flowgraph::ControlFlowGraph::with_function(&function);
    let dom = cranelift_codegen::dominator_tree::DominatorTree::with_function(&function, &cfg);
    let mut loops = cranelift_codegen::loop_analysis::LoopAnalysis::new();
    loops.compute(&function, &cfg, &dom);
    assert_capture_projection_count(&function, &loops, addresses, captures);
    assert_loop_body_admits_capture(&function, &cfg, &loops);
}

fn lower_capture_loop(
    program: &ResidualProgram,
    caller: usize,
    unit: &super::super::lane_unit::Unit,
    header: usize,
) -> (ir::Function, &'static [*const (); LaneHelper::COUNT]) {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let addresses = LaneHelper::addresses();
    let region = lower(
        &program,
        caller as u32,
        &unit,
        LaneHelpers::Process(addresses),
        &[],
        &Default::default(),
        VmFacts::STATIC,
        &[],
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &[],
        (&[], &[], &[]),
        &[],
        &[],
        Coverage::PrefixFrom(header),
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .expect("capture loop region");
    (region.function, addresses)
}

fn assert_capture_projection_count(
    function: &ir::Function,
    loops: &cranelift_codegen::loop_analysis::LoopAnalysis,
    addresses: &[*const (); LaneHelper::COUNT],
    captures: usize,
) {
    let calls = capture_calls(
        &function,
        addresses[LaneHelper::FunctionCapture as usize] as usize,
    );
    assert_eq!(
        calls.len(),
        captures,
        "one shared capture projection per entry read"
    );
    for (block, _) in calls {
        assert!(
            loops.innermost_loop(block).is_none(),
            "capture admission must precede the loop"
        );
    }
}

fn assert_loop_body_admits_capture(
    function: &ir::Function,
    cfg: &cranelift_codegen::flowgraph::ControlFlowGraph,
    loops: &cranelift_codegen::loop_analysis::LoopAnalysis,
) {
    let body: Vec<_> = function
        .layout
        .blocks()
        .filter(|&block| loops.innermost_loop(block).is_some())
        .flat_map(|block| function.layout.block_insts(block))
        .collect();
    assert!(
        !body.iter().any(|&inst| matches!(
            function.dfg.insts[inst],
            ir::InstructionData::FloatCompare {
                cond: FloatCC::Equal,
                ..
            }
        )),
        "the admitted equality capture must not decode or compare f64 in the loop: {function}"
    );
    assert!(
        body.iter().any(|&inst| {
            let ir::InstructionData::IntCompare {
                cond: IntCC::Equal,
                args,
                ..
            } = function.dfg.insts[inst]
            else {
                return false;
            };
            args.into_iter().any(|value| {
                function.dfg.value_type(value) == types::I32
                    && entry_projected(&function, &cfg, &loops, value)
            })
        }),
        "an entry-projected I32 capture must feed the native equality: {function}"
    );
}

/// The calls of the capture admission `capture` names (its `Iconst` address feeds an indirect call), by block and instruction.
fn capture_calls(function: &ir::Function, capture: usize) -> Vec<(ir::Block, ir::Inst)> {
    function.layout.blocks().flat_map(|block|
        function.layout.block_insts(block).map(move |inst| (block, inst))).filter(|&(_, inst)| {
            if function.dfg.insts[inst].opcode() != ir::Opcode::CallIndirect { return false; }
            let target = function.dfg.resolve_aliases(function.dfg.inst_args(inst)[0]);
            let ir::ValueDef::Result(target, _) = function.dfg.value_def(target) else { return false };
            matches!(function.dfg.insts[target], ir::InstructionData::UnaryImm { opcode: ir::Opcode::Iconst, imm }
                if imm.bits() as usize == capture)
        }).collect()
}

/// Pushes the values the branches into `block` pass its parameter `index` (`cfg`'s predecessors). Whether every such branch
/// passed a value, and at least one branch passed one.
fn push_branch_arguments(
    function: &ir::Function,
    cfg: &cranelift_codegen::flowgraph::ControlFlowGraph,
    (block, index): (ir::Block, usize),
    pending: &mut Vec<ir::Value>,
) -> bool {
    let before = pending.len();
    for predecessor in cfg.pred_iter(block) {
        for branch in function.dfg.insts[predecessor.inst]
            .branch_destination(&function.dfg.jump_tables, &function.dfg.exception_tables)
        {
            if branch.block(&function.dfg.value_lists) == block {
                let Some(value) = branch
                    .args(&function.dfg.value_lists)
                    .nth(index)
                    .and_then(|arg| arg.as_value())
                else {
                    return false;
                };
                pending.push(value);
            }
        }
    }
    pending.len() != before
}

/// Whether `value` is an int32 projection of one entry capture: its definitions reach one `Ireduce` outside the loops
/// (`loops`), through the block parameters and branch arguments of the control flow (`cfg`).
fn entry_projected(
    function: &ir::Function,
    cfg: &cranelift_codegen::flowgraph::ControlFlowGraph,
    loops: &cranelift_codegen::loop_analysis::LoopAnalysis,
    value: ir::Value,
) -> bool {
    let mut pending = vec![value];
    let mut seen = BTreeSet::new();
    let mut origin = None;
    while let Some(value) = pending.pop() {
        let value = function.dfg.resolve_aliases(value);
        if !seen.insert(value) {
            continue;
        }
        match function.dfg.value_def(value) {
            ir::ValueDef::Param(block, index) => {
                if !push_branch_arguments(function, cfg, (block, index), &mut pending) {
                    return false;
                }
            }
            ir::ValueDef::Result(inst, _)
                if function.dfg.insts[inst].opcode() == ir::Opcode::Ireduce
                    && function
                        .layout
                        .inst_block(inst)
                        .is_some_and(|block| loops.innermost_loop(block).is_none()) =>
            {
                if origin.is_some_and(|other| other != value) {
                    return false;
                }
                origin = Some(value);
            }
            _ => return false,
        }
    }
    origin.is_some()
}

/// The relation-capture program comparing the entry's `bits` to `limit` as `comparison` (`operator`, `strict` for `===`).
fn relation_capture_source(comparison: &str, operator: &str, strict: bool) -> String {
    format!(
        r#"
                (function(){{
                    function make(limit){{class Entry{{constructor(){{this.bits=0;}}probe(){{return {comparison};}}}}
                        return {{entry:new Entry(),set(value){{limit=value;}},read(){{return limit;}}}};}}
                    function run(entry,count){{const owner=entry;let n=count|0,result=0;
                        while(n>0){{n=(n-1)|0;owner.bits=(owner.bits+1)|0;if(owner.probe())result=(result+1)|0;}}return result;}}
                    function expected(value){{let total=0;for(let i=1;i<=7;i++)if(i{operator}value)total++;return total;}}
                    const bundle=make(2);
                    for(let warm=0;warm<96;warm++){{bundle.entry.bits=0;if(run(bundle.entry,7)!==1)throw 'warm';}}
                    for(const value of [0,-0,1,2,2.5,NaN,Infinity,-Infinity,2n,'2',true,null,undefined,Symbol()]){{
                        bundle.set(value);bundle.entry.bits=0;
                        if(run(bundle.entry,7)!==expected(value)||bundle.entry.bits!==7||!Object.is(bundle.read(),value))throw 'capture value';
                    }}
                    let effects=0;
                    bundle.set({{valueOf(){{effects++;return 2;}}}});bundle.entry.bits=0;
                    if(run(bundle.entry,7)!=={}||effects!=={}||bundle.entry.bits!==7)throw 'coercion';
                    effects=0;bundle.set({{valueOf(){{effects++;bundle.set(3);return 2;}}}});bundle.entry.bits=0;
                    if(run(bundle.entry,7)!=={}||effects!=={}||bundle.entry.bits!==7)throw 'coercion mutation';
                    bundle.set({{valueOf(){{throw 'zero-trip coercion';}}}});bundle.entry.bits=0;
                    if(run(bundle.entry,0)!==0||bundle.entry.bits!==0)throw 'zero-trip';
                    bundle.set(2);bundle.entry.bits=0;if(run(bundle.entry,7)!==1)throw 'integer reentry';
                    function cold(count){{class Entry{{constructor(){{this.bits=0;}}probe(){{return this.bits{operator}hidden;}}}}
                        const result=run(new Entry(),count);let hidden=2;return result;}}
                    if(cold(0)!==0)throw 'zero-trip tdz';let caught=false;
                    try{{cold(1);}}catch(error){{caught=error instanceof ReferenceError;}}if(!caught)throw 'tdz';
                    throw 42;
                }})();
            "#,
        usize::from(!strict),
        if strict { 0 } else { 7 },
        usize::from(!strict),
        usize::from(!strict)
    )
}

/// Runs the relation-capture program `source` as both sources and both execution modes, each of which throws 42.
fn assert_relation_capture_throws(source: &str, operator: &str, reversed: bool) {
    for typescript in [false, true] {
        let program = if typescript {
            quench_runtime::Engine::specialize_typescript(source, "relation-capture.cts")
        } else {
            quench_runtime::Engine::specialize(source, "relation-capture.cjs")
        }
        .unwrap();
        for mode in [
            quench_runtime::ExecutionMode::Interpreted,
            quench_runtime::ExecutionMode::Compiled,
        ] {
            let mut vm =
                quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
            vm.set_execution_mode(mode);
            vm.programs.enable_js_lane_methods();
            let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
            assert_eq!(
                error.thrown_value(),
                Some(Value::integer(42)),
                "{operator}, reverse={reversed}, TS={typescript}, {mode:?}: {error}"
            );
        }
    }
}

/// The capture-entry program of `capture_entry_preserves_distinct_environments_and_mutations`, as CommonJS admits it.
fn capture_entry_source() -> String {
    let source = r#"
        function make(held,suspended){
            class State {constructor(state){this.state=state;}
                test(){return (this.state&held)!==0||this.state===suspended;}}
            return {task:new State(5),set(a,b){held=a;suspended=b;}};
        }
        function run(task,count){let result=0;while(count>0){count=(count-1)|0;
            task.state=(task.state+1)|0;if(task.test())result=(result+1)|0;}return result;}
        function expected(state,count,held,suspended){let result=0;for(let i=0;i<count;i++){
            state=(state+1)|0;if((state&held)!==0||state===suspended)result++;}return result;}
        const a=make(4,2),b=make(8,3);
        for(let warm=0;warm<96;warm++){run(a.task,17);run(b.task,17);}
        for(let mask=0;mask<16;mask++){a.set(mask,7);a.task.state=0;b.task.state=0;
            if(run(a.task,257)!==expected(0,257,mask,7)||run(b.task,257)!==expected(0,257,8,3))throw 'environment';}
        let effects=0;a.set({valueOf(){effects++;return 4;}},2);a.task.state=0;
        if(run(a.task,17)!==expected(0,17,4,2)||effects!==17)throw 'coercion';
        function tdz(count){const task={state:0,test(){return (this.state&held)!==0;}};
            const result=run(task,count);let held=4;return result;}
        if(tdz(0)!==0)throw 'zero-trip';
        let caught=false;try{tdz(1);}catch(error){caught=error instanceof ReferenceError;}
        if(!caught)throw 'tdz';throw 42;
    "#;
    // CommonJS admits this source inside a function environment. Keep that
    // capture ownership/layout rather than testing only global bindings.
    let source = format!(
        "(function(exports,require,module,__filename,__dirname){{{source}}})(undefined,undefined,undefined,undefined,undefined);"
    );
    source
}

/// The register-file base a comparison test's window starts at.
const COMPARISON_FRAME: usize = quench_runtime::vm::register_file::FRAME_CONTEXT;
// A window with its header (the receiver `UNDEFINED`, no captures) below register 0, as a body's entry reads it.
fn comparison_framed(registers: usize) -> Vec<Value> {
    let mut words = vec![Value::UNDEFINED; COMPARISON_FRAME + registers];
    let window = unsafe { words.as_mut_ptr().add(COMPARISON_FRAME) };
    // SAFETY: the header words lie below the window's register 0, in `words`.
    unsafe {
        crate::dispatch_fast::set_frame_word(
            window,
            quench_runtime::staged::frame::CONTEXT_THIS,
            Value::UNDEFINED.to_bits(),
        );
        crate::dispatch_fast::set_frame_word(
            window,
            quench_runtime::staged::frame::CONTEXT_BODY,
            0,
        );
    }
    words
}

/// Runs the numbers an int32 entry does not take (`-0`, infinities and NaN) through `entry`: each recovers before any guest
/// operation, the registers unchanged.
fn assert_recovering_numbers_leave(
    entry: super::super::BodyEntry,
    frame: &mut super::super::BodyRunContext,
    registers_len: usize,
) {
    // This region selects an int32 entry view. Other Number representations
    // must recover before any guest operation, preserving their exact bits.
    for input in [-0.0, f64::NEG_INFINITY, f64::INFINITY, f64::NAN] {
        let mut registers = comparison_framed(registers_len);
        registers[COMPARISON_FRAME] = Value::number(input);
        let before = registers.clone();
        let window = unsafe { registers.as_mut_ptr().add(COMPARISON_FRAME) };
        let BodyReturn {
            status,
            value: word,
        } = unsafe {
            entry(
                &mut frame.context,
                Value::UNDEFINED.to_bits(),
                0,
                window.cast(),
            )
        };
        // The entry's proof failed: the leave names it (`LaneExit::Entry`, which resumes
        // at the first record), not a PC the code would continue at.
        assert_eq!(
            (status, word),
            (NATIVE_JS_STOPPED, super::super::LaneExit::Entry.word())
        );
        assert_eq!(registers, before);
    }
}

/// The Numbers the native-to-int32 check runs: the boundary values, then 256 pseudo-random bit patterns.
fn int32_samples() -> impl Iterator<Item = f64> {
    let boundary = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        f64::from(i32::MIN),
        f64::from(i32::MAX),
        f64::from(i32::MIN) - 1.0,
        f64::from(i32::MAX) + 1.0,
        1.5,
        -1.5,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
        -f64::from_bits(1),
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        f64::MAX,
        -f64::MAX,
        EXACT_I64_TRUNCATION_LIMIT,
        -EXACT_I64_TRUNCATION_LIMIT,
        EXACT_I64_TRUNCATION_LIMIT.next_down(),
        -EXACT_I64_TRUNCATION_LIMIT.next_down(),
    ];
    let mut random = 0x517c_c1b7_2722_0a95_u64;
    boundary.into_iter().chain((0..256).map(move |_| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        f64::from_bits(random)
    }))
}
