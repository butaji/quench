//! The calls a function's rows decode, realized as direct calls of closed functions and as constructions.
use super::super::homes::{self, Registers};
use super::super::module::Edge;
use super::Definer;
use quench_layers::engine::closed::{Homes, Rep};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::abstract_frame::AbstractFrame;
use quench_runtime::staged::{Arguments, Callee, Invocation};

impl Definer<'_, '_, '_> {
    /// The call a row decoded, realized: a host edge the build knows (`console.log`), or a direct call of the
    /// one closed function its callee's facts name. Whether control falls into the next instruction.
    pub(super) fn call(
        &mut self,
        pc: usize,
        site: Invocation,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
        use quench_runtime::staged::Receiver;
        let Arguments::Window { first, count } = site.arguments else {
            return Err("a call with a list of arguments".into());
        };
        let arguments: Vec<Register> = (0..count).map(|at| first + at).collect();
        if let Callee::Register(register) = site.callee {
            if let Some(path) = self.hosts[usize::from(register)].clone() {
                return self.host_call(&path, &arguments, before);
            }
        }
        if let Some(falls) = self.realm_construction(site, before)? {
            return Ok(falls);
        }
        let callee = match site.callee {
            Callee::Known(function) => u32::from(function),
            Callee::Register(register) => {
                homes::closure(&*self.module.stage(), before.slots[usize::from(register)])
                    .ok_or("a callee the facts name no one function of")?
            }
            Callee::Method { .. } => *self
                .module
                .methods
                .get(&(self.index, pc))
                .ok_or("a method call the facts name no one function of")?,
        };
        let (declared, signature) = self.module.declared[callee as usize]
            .clone()
            .ok_or("a callee the solve does not reach")?;
        let constructed = match site.receiver {
            Receiver::Allocated => Some(self.allocate(pc, site.result)?),
            _ => None,
        };
        let mut passed = Vec::new();
        if signature.this {
            let this = match (site.receiver, constructed) {
                (_, Some(record)) => record,
                (Receiver::Register(register), _) => {
                    self.operand(Operand::register(register), Rep::Word, before)?
                }
                (Receiver::This { path: None }, _) => self.this.ok_or("a `this` the caller takes none of")?,
                _ => code::constant(self.builder, types::I64, code::UNDEFINED_WORD as i64),
            };
            passed.push(this);
        }
        let params = &signature.params[usize::from(signature.this)..];
        for ((&(parameter, _), &rep), &ty) in signature.homes.iter().zip(&signature.passed).zip(params) {
            let argument = arguments
                .get(usize::from(parameter))
                .ok_or("a parameter its call does not pass")?;
            let value = self.operand(Operand::register(*argument), rep, before)?;
            debug_assert_eq!(self.builder.func.dfg.value_type(value), ty);
            passed.push(value);
        }
        let abi = self.module.abi(&signature);
        let reference = self.import(declared, abi);
        let results = code::call(self.builder, reference, &passed);
        let result = match constructed {
            Some(record) => Some((record, Rep::Word)),
            None => results.first().copied().zip(signature.returned),
        };
        if let Some((value, rep)) = result {
            let mut homes = Registers {
                program: self.module.program,
                vars: &self.vars,
                reps: &self.signature.reps,
                before,
                refused: None,
                this: self.this,
                wrapped: None,
            };
            homes.write(self.builder, site.result, value, rep);
            if let Some(why) = homes.refused {
                return Err(why);
            }
        }
        if site.returns {
            self.ret(site.result, super::flow::ReturnSource::Written)?;
            return Ok(false);
        }
        Ok(true)
    }

    /// A construction of a realm constructor the build holds whole: `new Date()`, the time value the clock edge reads
    /// (`dates`). `None` where the call is no such construction.
    pub(super) fn realm_construction(&mut self, site: Invocation, before: &AbstractFrame) -> Result<Option<bool>, String> {
        use quench_runtime::staged::Receiver;
        use quench_runtime::vm::native_rows::Made;
        let (Receiver::Allocated, Callee::Register(callee)) = (site.receiver, site.callee) else {
            return Ok(None);
        };
        if self.module.stage().made(before.slots[usize::from(callee)]) != Some(Made::Time) {
            return Ok(None);
        }
        if !matches!(site.arguments, Arguments::Window { count: 0, .. }) {
            return Err("a Date of arguments".into());
        }
        let time = self.edge(Edge::TimeValue, &[])[0];
        self.write(site.result, time, Rep::Float64, before)?;
        if site.returns {
            self.ret(site.result, super::flow::ReturnSource::Written)?;
            return Ok(Some(false));
        }
        Ok(Some(true))
    }

    /// The function reference of declaration `declared` with signature `abi`, in the function being defined.
    pub(super) fn import(&mut self, declared: u32, abi: ir::Signature) -> ir::FuncRef {
        let signature = self.builder.import_signature(abi);
        let name = self
            .builder
            .func
            .declare_imported_user_function(ir::UserExternalName::new(
                NATIVE_FUNCTION_NAMESPACE,
                declared,
            ));
        self.builder.import_function(ir::ExtFuncData {
            name: ir::ExternalName::user(name),
            signature,
            colocated: true,
            patchable: false,
        })
    }
}
