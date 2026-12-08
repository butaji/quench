//! The lowering of a staged row to the VM operation it calls out for (`call_out`), split along
//! the families the operations group by.

use super::*;

/// What the host completes in place of a row whose words leave part of it (`Vm::call_out_row`): the
/// register it defines, and whether its owner is the running activation (`CallOut::names_activation`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HostStep {
    pub destination: Option<Register>,
    pub names_activation: bool,
}

impl<W, P> Operation<W, P> {
    /// The host's step of a row it completes in place: a row that calls out, or one whose words
    /// leave the rest to a typed frame capability the host answers (`HostStepFrame::property_key`,
    /// `for_in_next`, `protocol`, `global_name`).
    /// The global-name step a row leaves to the host where its words leave it (`HostStepFrame::global_name`),
    /// with the register it defines: a write, a `typeof`, a script-top-level lexical binding's load or store.
    /// A name read's row decides by the frame's binding proof first, and takes no in-place host step.
    pub fn host_global_name(&self) -> Option<(GlobalName, Option<Register>)> {
        Some(match *self {
            Self::GlobalWrite {
                atom,
                site,
                initialize,
                ..
            } => (
                GlobalName::Write {
                    atom,
                    site,
                    initialize,
                },
                None,
            ),
            Self::GlobalLexicalStore {
                declaration,
                site,
                initialize,
                ..
            } => (
                GlobalName::LexicalStore {
                    declaration,
                    site,
                    initialize,
                },
                None,
            ),
            _ => return self.host_global_read(),
        })
    }

    /// `host_global_name` of the reads: a `typeof`, and a script-top-level lexical binding's load.
    fn host_global_read(&self) -> Option<(GlobalName, Option<Register>)> {
        Some(match *self {
            Self::GlobalTypeof {
                destination,
                atom,
                site,
            } => (GlobalName::Typeof { atom, site }, Some(destination)),
            Self::GlobalLexicalLoad {
                destination,
                declaration,
                site,
            } => (
                GlobalName::LexicalLoad { declaration, site },
                Some(destination),
            ),
            _ => return None,
        })
    }

    pub fn host_step(&self) -> Option<HostStep> {
        if let Some((_, destination)) = self.host_global_name() {
            return Some(HostStep {
                destination,
                names_activation: true,
            });
        }
        if let Self::Protocol { step, destination, .. } = *self {
            return Some(HostStep {
                destination,
                names_activation: step.names_activation(),
            });
        }
        if let Self::PropertyKey { destination, .. } | Self::ForInNext { destination, .. } = *self {
            return Some(HostStep {
                destination: Some(destination),
                names_activation: false,
            });
        }
        let (call, destination) = self.call_out()?;
        Some(HostStep {
            destination,
            names_activation: call.names_activation(),
        })
    }

    /// The VM operation of a row that calls out, and the register it defines, if any; `None`
    /// for a row that never does.
    pub fn call_out(&self) -> Option<(CallOut, Option<Register>)> {
        Some(match *self {
            Self::Equality {
                destination,
                left,
                right,
                strict,
                negated,
            } => (
                CallOut::Equality {
                    left,
                    right,
                    strict,
                    negated,
                },
                Some(destination),
            ),
            Self::Binary {
                destination,
                left,
                right,
                operator,
            } => (
                CallOut::Binary {
                    left,
                    right,
                    operator,
                },
                Some(destination),
            ),
            _ => return self.iteration_call_out(),
        })
    }

    /// The iteration rows of `call_out`: a protocol step, a for-in key and an enumerated read.
    fn iteration_call_out(&self) -> Option<(CallOut, Option<Register>)> {
        Some(match *self {
            Self::EnumeratedGet {
                destination,
                base,
                key,
                ..
            } => (CallOut::EnumeratedGet { base, key }, Some(destination)),
            _ => return self.binding_call_out(),
        })
    }

    /// The environment rows of `call_out`: the locals, the arguments and the environment clone.
    fn binding_call_out(&self) -> Option<(CallOut, Option<Register>)> {
        Some(match *self {
            Self::LoadEnvLocal { destination, slot } => {
                (CallOut::LoadEnvLocal { slot }, Some(destination))
            }
            Self::StoreEnvLocal {
                source,
                slot,
                result,
                initialize,
            } => (
                CallOut::StoreEnvLocal {
                    source,
                    slot,
                    initialize,
                },
                result,
            ),
            Self::ArgumentsLength { destination, slot } => {
                (CallOut::ArgumentsLength { slot }, Some(destination))
            }
            Self::ArgumentGet {
                destination,
                index,
                slot,
            } => (CallOut::ArgumentGet { index, slot }, Some(destination)),
            Self::CloneEnv { plan } => (CallOut::CloneEnv { plan }, None),
            _ => return self.operator_call_out(),
        })
    }

    /// The operator rows of `call_out`: a `delete`, and a comparison jump's decision.
    fn operator_call_out(&self) -> Option<(CallOut, Option<Register>)> {
        Some(match *self {
            Self::Delete {
                destination,
                base,
                key,
                strict,
            } => (CallOut::Delete { base, key, strict }, Some(destination)),
            Self::CompareJump {
                comparison,
                left,
                right,
                ..
            } => (
                CallOut::Decide {
                    left: left.register_index()?,
                    right: right.register_index()?,
                    operator: comparison.operator()?,
                },
                None,
            ),
            _ => return self.call_out_of_call(),
        })
    }

    /// The VM operation of a call row the VM gathers the arguments of (`spread`), and the register it
    /// defines; `None` for any other row.
    fn call_out_of_call(&self) -> Option<(CallOut, Option<Register>)> {
        Some(match *self {
            Self::SpreadCall {
                destination,
                callee,
                receiver,
                arguments,
                passing,
            } => (
                CallOut::Spread {
                    callee,
                    receiver,
                    arguments,
                    passing,
                },
                Some(destination),
            ),
            Self::SuperCall {
                destination,
                callee,
                arguments,
                passing,
            } => (
                CallOut::SuperCall {
                    callee,
                    arguments,
                    passing,
                },
                Some(destination),
            ),
            _ => return None,
        })
    }
}
