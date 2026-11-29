//! Call and construction proofs: a direct call to a proven function, a loud-print host call, or a
//! construction whose class layout is closed.

use quench_runtime::bytecode::{Op, WideInstruction};
use quench_runtime::compile::aot_facts::HostOp;
use quench_runtime::staged::{Arguments, DecodeContext, Invocation};

use super::super::UnsupportedReason;
use super::{Checker, Rep, Sites, set};

impl Checker<'_> {
    pub(super) fn check_invocation(
        &mut self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
        reps: &mut [Rep],
        sites: &mut Sites,
    ) -> Result<(), UnsupportedReason> {
        let invocation =
            Invocation::of(ins, DecodeContext::of(self.program)).ok_or(UnsupportedReason::Op {
                function: id,
                pc,
                op: "an undecodable call",
            })?;
        if matches!(invocation.arguments, Arguments::List(_)) {
            return Err(UnsupportedReason::Source {
                function: id,
                pc,
                what: "a call-argument list",
            });
        }
        if ins.op() == Op::Construct {
            return self.check_construct(id, pc, invocation, sites);
        }
        if self.facts.host_operation(id, pc).is_some() {
            return self.check_host(id, pc, ins, invocation, reps, sites);
        }
        self.check_call(id, pc, ins, invocation, reps, sites)
    }

    fn check_host(
        &mut self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
        invocation: Invocation,
        reps: &mut [Rep],
        sites: &mut Sites,
    ) -> Result<(), UnsupportedReason> {
        let host = self
            .facts
            .host_operation(id, pc)
            .expect("a checked host call");
        if host != HostOp::Void || invocation.arguments.count() != 1 {
            return Err(UnsupportedReason::Op {
                function: id,
                pc,
                op: "a host operation outside loud-print",
            });
        }
        sites.hosts[pc as usize] = Some(host);
        set(reps, ins.a(), Rep::Int);
        Ok(())
    }

    fn check_call(
        &mut self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
        invocation: Invocation,
        reps: &mut [Rep],
        sites: &mut Sites,
    ) -> Result<(), UnsupportedReason> {
        let target =
            self.facts
                .function_facts(id)
                .proven_call_target(pc)
                .ok_or(UnsupportedReason::Op {
                    function: id,
                    pc,
                    op: "an unproven call",
                })?;
        if invocation.arguments.count() > self.program.function(target as usize).params {
            return Err(UnsupportedReason::Source {
                function: id,
                pc,
                what: "more call arguments than parameters",
            });
        }
        sites.calls[pc as usize] = Some(target);
        set(reps, ins.a(), Rep::Int);
        Ok(())
    }

    fn check_construct(
        &mut self,
        id: u32,
        pc: u32,
        invocation: Invocation,
        sites: &mut Sites,
    ) -> Result<(), UnsupportedReason> {
        let class =
            self.facts
                .function_facts(id)
                .construct_target(pc)
                .ok_or(UnsupportedReason::Op {
                    function: id,
                    pc,
                    op: "an unproven construction",
                })?;
        let layout = self.class_layout(class)?;
        if invocation.arguments.count() > self.program.function(class as usize).params {
            return Err(UnsupportedReason::Source {
                function: id,
                pc,
                what: "more construction arguments than parameters",
            });
        }
        sites.constructs[pc as usize] = Some(super::super::ConstructSite {
            class,
            size: layout.size,
        });
        self.arena = true;
        Ok(())
    }

    pub(super) fn allocates(&self, id: u32) -> bool {
        self.program
            .function(id as usize)
            .instructions()
            .any(|instruction| instruction.op() == Op::Construct)
    }
}
