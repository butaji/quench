//! Host-side inputs and output for verified scalar JS entries.

use super::NodeHost;
use quench_runtime::Value;
use quench_runtime::staged::scalar_realm::closed::io::{HostCallKind, ScalarHost, ScalarValue};

/// The immutable entry facts that admit only a plain scalar-safe host configuration.
#[derive(Clone, Copy)]
pub(crate) struct ScalarRealmFacts {
    pub(crate) plain_file: bool,
    pub(crate) no_commonjs_entry: bool,
    pub(crate) no_eval_print: bool,
    pub(crate) not_building_snapshot: bool,
    pub(crate) not_bootstrapped: bool,
    pub(crate) scalar_console_available: bool,
    pub(crate) exec_argv_empty: bool,
    pub(crate) node_options_absent: bool,
    pub(crate) no_pending_deprecation: bool,
    pub(crate) no_hmr: bool,
    pub(crate) no_worker: bool,
    pub(crate) no_polls: bool,
}

impl ScalarRealmFacts {
    fn allows(self) -> bool {
        self.plain_file
            && self.no_commonjs_entry
            && self.no_eval_print
            && self.not_building_snapshot
            && self.not_bootstrapped
            && self.scalar_console_available
            && self.exec_argv_empty
            && self.node_options_absent
            && self.no_pending_deprecation
            && self.no_hmr
            && self.no_worker
            && self.no_polls
            && !crate::modules::console_shared_vm::scalar_stdout_colorization_possible()
            && std::env::var_os(crate::shared_run::CHILD_RUNNER_ENV).is_none()
    }
}

/// Proof that the host seed admits the VM-free scalar CLI path.
pub(crate) struct ScalarRealmPermit(());

pub(crate) struct NodeScalarHost<'a> {
    argv: &'a [String],
}

impl<'a> NodeScalarHost<'a> {
    /// A CLI adapter that needs only immutable argv and the default stdout sink.
    pub(crate) fn from_cli_args(argv: &'a [String], _permit: ScalarRealmPermit) -> Self {
        Self { argv }
    }
}

impl ScalarHost for NodeScalarHost<'_> {
    type Error = std::convert::Infallible;

    fn argument(&self, index: u32) -> Option<&str> {
        self.argv.get(index as usize).map(String::as_str)
    }

    fn coerce(&mut self, kind: HostCallKind, value: ScalarValue) -> Result<Value, Self::Error> {
        if let HostCallKind::ConsoleLog = kind {
            unreachable!("console output is not a coercion")
        }
        match value {
            ScalarValue::NoArgument => Ok(Value::number(0.0)),
            ScalarValue::ArgumentText(index) => {
                let text = self
                    .argument(index)
                    .expect("proof admits present argv text");
                Ok(Value::number(
                    quench_runtime::staged::scalar_realm::closed::io::string_to_number(text),
                ))
            }
            ScalarValue::Guest(value) => Ok(guest_number(value)),
            ScalarValue::HostCall(_) => unreachable!("closed proof excludes host-call values"),
        }
    }

    fn write_line(&mut self, value: Value) -> Result<(), Self::Error> {
        let number = value
            .as_number()
            .expect("closed proof admits numeric console.log arguments only");
        let mut line = crate::modules::console_shared_vm::format_scalar_number(number);
        line.push('\n');
        let _ =
            crate::modules::process_shared_vm::write_scalar_stdout_with_sink(None, line.as_bytes());
        Ok(())
    }
}

fn guest_number(value: Value) -> Value {
    if value.as_number().is_some() {
        return value;
    }
    if value == Value::UNDEFINED {
        return Value::number(f64::NAN);
    }
    if value == Value::NULL || value == Value::FALSE {
        return Value::number(0.0);
    }
    if value == Value::TRUE {
        return Value::number(1.0);
    }
    unreachable!("closed proof excludes non-primitive Number inputs")
}

impl NodeHost {
    /// Issues the private witness only when immutable entry and environment facts admit it.
    pub(crate) fn scalar_cli_permit(facts: ScalarRealmFacts) -> Option<ScalarRealmPermit> {
        facts.allows().then_some(ScalarRealmPermit(()))
    }
}
