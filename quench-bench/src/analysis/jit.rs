use super::input::EngineInput;
use super::stats::is_sha256;
use crate::JitMode;

pub(super) fn validate_engine(
    engine: &EngineInput,
    _suite: crate::Suite,
    jit_mode: JitMode,
) -> Result<(), String> {
    if !provenance_present(engine) {
        return Err(format!("{} is missing executable provenance", engine.name));
    }
    if !jit_proof_valid(engine, jit_mode) {
        return Err(format!(
            "{} lacks valid JIT-mode proof for this suite",
            engine.name
        ));
    }
    Ok(())
}

/// How an engine's argument vector must look for its JIT mode to be proven.
enum ArgvRule {
    Unconstrained,
    Empty,
    Contains(&'static str),
    Lacks(&'static str),
}

impl ArgvRule {
    fn accepts(&self, argv: &[String]) -> bool {
        match self {
            Self::Unconstrained => true,
            Self::Empty => argv.is_empty(),
            Self::Contains(needle) => argv.iter().any(|arg| arg == *needle),
            Self::Lacks(needle) => !argv.iter().any(|arg| arg == *needle),
        }
    }
}

/// One accepted JIT-mode proof: the engine and mode it applies to, and what its provenance
/// must show.
struct JitProofRule {
    engine: &'static str,
    mode: JitMode,
    jit_mode: &'static str,
    environment: Option<(&'static str, &'static str)>,
    argv: ArgvRule,
    proof: &'static str,
}

impl JitProofRule {
    fn accepts(&self, engine: &EngineInput) -> bool {
        engine.jit_mode == self.jit_mode
            && self.environment.is_none_or(|(key, value)| {
                engine
                    .environment
                    .get(key)
                    .is_some_and(|actual| actual == value)
            })
            && self.argv.accepts(&engine.argv)
            && engine.jit_proof.contains(self.proof)
    }
}

const JIT_PROOF_RULES: [JitProofRule; 7] = [
    JitProofRule {
        engine: "quench",
        mode: JitMode::NoJit,
        jit_mode: "interpreter",
        environment: None,
        argv: ArgvRule::Contains("--no-jit"),
        proof: crate::engines::INTERPRETER_PROOF,
    },
    JitProofRule {
        engine: "quickjs",
        mode: JitMode::NoJit,
        jit_mode: "interpreter",
        environment: None,
        argv: ArgvRule::Unconstrained,
        proof: "interpreter",
    },
    JitProofRule {
        engine: "bun",
        mode: JitMode::NoJit,
        jit_mode: "disabled-and-probed",
        environment: Some(("BUN_JSC_useJIT", "0")),
        argv: ArgvRule::Unconstrained,
        proof: "useJIT=false",
    },
    JitProofRule {
        engine: "node",
        mode: JitMode::NoJit,
        jit_mode: "disabled-and-probed",
        environment: None,
        argv: ArgvRule::Contains("--jitless"),
        proof: "true",
    },
    JitProofRule {
        engine: "quench",
        mode: JitMode::Jit,
        jit_mode: "enabled-by-default",
        environment: None,
        argv: ArgvRule::Empty,
        proof: "default JIT",
    },
    JitProofRule {
        engine: "bun",
        mode: JitMode::Jit,
        jit_mode: "enabled-and-probed",
        environment: Some(("BUN_JSC_useJIT", "1")),
        argv: ArgvRule::Unconstrained,
        proof: "useJIT=true",
    },
    JitProofRule {
        engine: "node",
        mode: JitMode::Jit,
        jit_mode: "enabled-and-probed",
        environment: None,
        argv: ArgvRule::Lacks("--jitless"),
        proof: "completed compiling",
    },
];

fn provenance_present(engine: &EngineInput) -> bool {
    !engine.executable.is_empty()
        && !engine.version.trim().is_empty()
        && is_sha256(&engine.executable_sha256)
        && !engine.jit_proof_command.is_empty()
        && !engine.inherits_environment
}

fn jit_proof_valid(engine: &EngineInput, jit_mode: JitMode) -> bool {
    JIT_PROOF_RULES
        .iter()
        .any(|rule| rule.engine == engine.name && rule.mode == jit_mode && rule.accepts(engine))
}
