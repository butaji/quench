//! Call and construction proofs: a direct call to a proven function, a closed-set dispatch, a host
//! operation, or a construction whose class layout is closed.

use quench_runtime::bytecode::{Op, WideInstruction};
use quench_runtime::compile::aot_facts::HostOp;
use quench_runtime::staged::{Arguments, DecodeContext, Invocation};

use super::super::{CallSite, ConstructSite, HostSite, UnsupportedReason};
use super::{Checker, Rep, Sites, State, rep, set};

impl Checker<'_> {
    pub(super) fn check_invocation(&mut self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], sites: &mut Sites, state: &mut State) -> Result<(), UnsupportedReason> {
        let invocation = Invocation::of(ins, DecodeContext::of(self.program)).ok_or(UnsupportedReason::Op { function: id, pc, op: "an undecodable call" })?;
        if matches!(invocation.arguments, Arguments::List(_)) {
            return Err(UnsupportedReason::Source { function: id, pc, what: "a call-argument list" });
        }
        if ins.op() == Op::Construct {
            return self.check_construct(id, pc, ins, reps, sites, state);
        }
        if let Some(host) = self.facts.host_operation(id, pc) {
            return self.check_host(id, pc, ins, host, invocation, reps, sites, state);
        }
        self.check_call(id, pc, ins, invocation, reps, sites)
    }

    fn check_host(&mut self, id: u32, pc: u32, ins: WideInstruction, op: HostOp, invocation: Invocation, reps: &mut [Rep], sites: &mut Sites, state: &mut State) -> Result<(), UnsupportedReason> {
        if op == HostOp::Void && invocation.arguments.count() != 1 {
            return Err(UnsupportedReason::Op { function: id, pc, op: "a host print without one argument" });
        }
        let string = matches!(invocation.arguments, Arguments::Window { first, .. } if rep(reps, first) == Rep::String);
        sites.hosts[pc as usize] = Some(HostSite { op, string });
        set(reps, ins.a(), host_result(op, state));
        Ok(())
    }

    fn check_call(&mut self, id: u32, pc: u32, ins: WideInstruction, invocation: Invocation, reps: &mut [Rep], sites: &mut Sites) -> Result<(), UnsupportedReason> {
        if let Some((_, targets)) = self.facts.closed_call_sets(id).into_iter().find(|(site, _)| *site == pc) {
            sites.calls[pc as usize] = Some(CallSite { target: None, set: targets });
            set(reps, ins.a(), Rep::Unknown);
            return Ok(());
        }
        let target = self.facts.function_facts(id).proven_call_target(pc).or_else(|| self.facts.function_facts(id).call_target(pc));
        let Some(target) = target else {
            let targets = (0..self.program.function_count() as u32).collect();
            sites.calls[pc as usize] = Some(CallSite { target: None, set: targets });
            set(reps, ins.a(), Rep::Unknown);
            return Ok(());
        };
        if invocation.arguments.count() > self.program.function(target as usize).params {
            return Err(UnsupportedReason::Source { function: id, pc, what: "more call arguments than parameters" });
        }
        sites.calls[pc as usize] = Some(CallSite { target: Some(target), set: Vec::new() });
        set(reps, ins.a(), Rep::Unknown);
        Ok(())
    }

    fn check_construct(&mut self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], sites: &mut Sites, state: &mut State) -> Result<(), UnsupportedReason> {
        let target = self.facts.function_facts(id).construct_target(pc);
        let host = self.facts.host_operation(id, pc);
        if target.is_none() && !matches!(host, Some(HostOp::Array | HostOp::Object)) {
            return Err(UnsupportedReason::Op { function: id, pc, op: "an unproven construction" });
        }
        let methods = target.map(|class| self.methods(class)).unwrap_or_default();
        sites.constructs[pc as usize] = Some(ConstructSite { class: target, host, methods });
        set(reps, ins.a(), Rep::Allocated);
        state.allocates = true;
        self.arena = true;
        Ok(())
    }

    /// The prototype method handles a class's layout names.
    fn methods(&self, class: u32) -> Vec<(u32, u32)> {
        self.facts
            .layout(class)
            .iter()
            .filter_map(|(atom, ty)| {
                let fid = ty.body_index()?;
                let slot = self.fields.binary_search_by_key(atom, |(atom, _)| *atom).ok()?;
                Some((self.fields[slot].1, fid))
            })
            .collect()
    }
}

fn host_result(op: HostOp, state: &mut State) -> Rep {
    match op {
        HostOp::Number | HostOp::Length | HostOp::Push | HostOp::Void => Rep::Int,
        HostOp::String => Rep::String,
        HostOp::Object | HostOp::Array => {
            state.allocates = true;
            Rep::Allocated
        }
    }
}
