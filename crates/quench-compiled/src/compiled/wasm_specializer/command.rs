//! Closed input facts for the optimizing Wasm specializer. Only bounded,
//! context-free leaves can replace the VM entry with process provisioning.
use super::*;
use crate::compiled::closed_code as code;
use quench_emit::codegen::isa::TargetIsa;
use quench_facts::host_edges::HostEdge as Edge;
use quench_runtime::vm::wasm::command::{Command, Process};

pub trait Symbols {
    fn edge(&self, b: &mut Builder<'_>, edge: Edge, args: &[ir::Value]) -> Vec<ir::Value>;
    fn storage(&self, b: &mut Builder<'_>, bytes: usize) -> ir::Value;
    fn body(&self, b: &mut Builder<'_>, signature: ir::Signature) -> ir::FuncRef;
}

pub enum Entry<'a> {
    Vm,
    Process(Binding<'a>),
}

pub struct Binding<'a> {
    command: &'a Command,
    symbols: &'a dyn Symbols,
}

pub fn specialize(
    command: &Command,
    isa: &dyn TargetIsa,
    symbols: &dyn Symbols,
) -> Result<(ir::Function, ir::Function), String> {
    command.with_program(|vm, id, declared| {
        let code = command.program();
        let index = command.index() as usize;
        let count = code.function_count();
        let analysis = Analysis {
            declared: Some(declared),
            callouts: false,
            grows_memory: wasm_growth::growing_functions(code, count, false),
            ..Analysis::new(vm, id, code, Value::UNDEFINED)
        };
        let plan = analysis
            .plan(index, &BitSet::from_fn(count, |_| false), &mut None)
            .ok_or("Wasm command has no closed plan")?;
        let function = code.function(index);
        let instructions: Vec<_> = function.instructions().collect();
        if !is_leaf(&instructions, &plan, function.registers) {
            return Err("Wasm command requires a VM context".into());
        }
        for (pc, &instruction) in instructions
            .iter()
            .enumerate()
            .filter(|(pc, _)| plan.reachable(*pc))
        {
            let mut bounded = true;
            quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |target| {
                bounded &= target > pc
            });
            if !bounded {
                return Err("Wasm command requires interrupt polling".into());
            }
        }
        let mut plans: Vec<_> = (0..count).map(|_| None).collect();
        plans[index] = Some(plan.interface());
        let residual = WasmSpecializer {
            admitted: wasm_admission().ok_or("Wasm specialization refused")?,
            index,
            plans: &plans,
            full_plan: &plan,
            reference_site_ids: &[],
            tier: WasmTierChoice::Optimizing {
                analysis: &analysis,
                isa,
                guarded: false,
                fixed_base: None,
                diagnostics: Diagnostics::from(false),
                entry: Entry::Process(Binding { command, symbols }),
            },
        }
        .specialize(code)?;
        let WasmResidual::Compiled(body, entry) = residual else {
            return Err("expected optimizing Wasm residual".into());
        };
        Ok((*body, *entry))
    })
}

struct Emit<'a, 'b> {
    b: &'a mut Builder<'b>,
    symbols: &'a dyn Symbols,
    body: ir::FuncRef,
    memory: MemoryArguments,
    store: [ir::Value; 3],
}

impl Process for Emit<'_, '_> {
    type Int = ir::Value;
    type Error = std::convert::Infallible;
    fn argument(&mut self, index: u32) -> ir::Value {
        let index = code::number(self.b, f64::from(index));
        let text = self.symbols.edge(self.b, Edge::ArgumentString, &[index])[0];
        let number = self.symbols.edge(self.b, Edge::StringNumber, &[text])[0];
        code::narrow(self.b, number)
    }
    fn invoke(&mut self, input: ir::Value) -> Result<ir::Value, Self::Error> {
        let [context, base, length] = self.store;
        let args = self.memory.arguments(context, base, length, [input]);
        let results = code::call(self.b, self.body, &args);
        let success = code::word_is(self.b, results[0], 0);
        let resume = self.b.create_block();
        let trap = self.b.create_block();
        code::branch(self.b, success, resume, trap);
        self.b.switch_to_block(trap);
        let error = code::constant(self.b, types::I32, 1);
        code::ret(self.b, &[error]);
        self.b.switch_to_block(resume);
        Ok(results[1])
    }
    fn line(&mut self, value: ir::Value) {
        let word = code::sign_extended(self.b, value);
        self.symbols.edge(self.b, Edge::LineInteger, &[word]);
        self.symbols.edge(self.b, Edge::LineEnd, &[]);
    }
}

impl Binding<'_> {
    pub(super) fn entry(
        self,
        isa: &dyn TargetIsa,
        plan: &Plan,
        memory: MemoryArguments,
    ) -> ir::Function {
        let signature = quench_emit::call_signature::typed_signature(
            isa.default_call_conv(),
            &[],
            &[types::I32],
        );
        let mut f = ir::Function::with_name_signature(
            ir::UserFuncName::user(0, Edge::ALL.len() as u32 + 1),
            signature,
        );
        let mut cx = code::FunctionBuilderContext::new();
        let mut b = Builder::new(&mut f, &mut cx);
        let block = b.create_block();
        b.switch_to_block(block);
        let body = self.symbols.body(
            &mut b,
            internal_signature(memory, &plan.params, plan.result, BODY_CALL_CONV),
        );
        let context = code::constant(&mut b, types::I64, 0);
        let bytes = self.command.bytes();
        let base = if bytes == 0 {
            context
        } else {
            self.symbols.storage(&mut b, bytes)
        };
        let length = code::constant(&mut b, types::I64, bytes as i64);
        let mut stage = Emit {
            b: &mut b,
            symbols: self.symbols,
            body,
            memory,
            store: [context, base, length],
        };
        let Ok(()) = self.command.run(&mut stage);
        let ok = code::constant(&mut b, types::I32, 0);
        code::ret(&mut b, &[ok]);
        b.seal_all_blocks();
        b.finalize(isa.frontend_config());
        f
    }
}
