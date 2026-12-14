use crate::*;

#[path = "interpreter_probe.rs"]
mod interpreter_probe;
pub(crate) use interpreter_probe::INTERPRETER_PROOF;

impl EngineSpec {
    pub(crate) fn record(&self) -> EngineRecord {
        EngineRecord {
            name: self.name.to_string(),
            executable: self.executable.display().to_string(),
            executable_sha256: self.executable_sha256.clone(),
            version: self.version.clone(),
            argv: self.argv.clone(),
            environment: self.env.clone(),
            inherits_environment: false,
            jit_mode: self.jit_mode.to_string(),
            jit_proof_command: self.jit_proof_command.clone(),
            jit_proof: self.jit_proof.clone(),
            webassembly: self.webassembly,
        }
    }
}

pub(crate) fn prepare_engines(options: &Options) -> Vec<EngineSpec> {
    let engines = if options.jit_wasm_selective_ab {
        let [selective_off, selective_on] = quench_selective_ab_pair(options);
        vec![
            selective_off,
            selective_on,
            bun_engine(options),
            node_engine(options),
        ]
    } else {
        options
            .suite
            .engine_names()
            .iter()
            .map(|name| match *name {
                "quench" => quench_engine(options),
                "quickjs" => quickjs_engine(options),
                "bun" => bun_engine(options),
                "node" => node_engine(options),
                _ => unreachable!("suites name only known engines"),
            })
            .collect()
    };
    engines
        .into_iter()
        .map(|mut engine| {
            engine.webassembly = probe_webassembly(&engine);
            engine
        })
        .collect()
}

pub(crate) fn quench_selective_ab_pair(options: &Options) -> [EngineSpec; 2] {
    let config = &SELECTIVE_HANDOFF_CONFIG;
    [
        (config.off_engine, config.off_value),
        (config.on_engine, config.on_value),
    ]
    .map(|(name, value)| {
        let mut arm = quench_engine(options);
        arm.name = name;
        arm.env.insert(config.switch_env.into(), value.into());
        arm.jit_proof = format!(
            "{}; diagnostic selective CallKnown handoff A/B arm with {}={value}; not for qualification",
            arm.jit_proof, config.switch_env
        );
        arm
    })
}

/// Runs `typeof WebAssembly` with the engine's measurement arguments and environment.
pub(crate) fn probe_webassembly(engine: &EngineSpec) -> bool {
    let mut args = engine.argv.iter().map(String::as_str).collect::<Vec<_>>();
    args.extend(["-e", "console.log(typeof WebAssembly)"]);
    let probe = capture(&engine.executable, &args, &engine.env);
    probe.status == 0 && probe.stdout.trim() == "object"
}

pub(crate) fn node_engine(options: &Options) -> EngineSpec {
    let no_jit = options.jit_mode == JitMode::NoJit;
    let mut node = spec(
        "node",
        &options.node,
        if no_jit {
            vec!["--jitless".into()]
        } else {
            Vec::new()
        },
        BTreeMap::new(),
    );
    node.version = version(&node.executable, &["--version"], &node.env);
    if no_jit {
        prove_node_no_jit(&mut node);
    } else {
        prove_node_jit(&mut node);
    }
    node
}

fn prove_node_no_jit(node: &mut EngineSpec) {
    node.jit_proof_command = vec![
        node.executable.display().to_string(),
        "--jitless".into(),
        "-e".into(),
        "console.log(process.execArgv.includes('--jitless'))".into(),
    ];
    let proof = capture(
        &node.executable,
        &[
            "--jitless",
            "-e",
            "console.log(process.execArgv.includes('--jitless'))",
        ],
        &node.env,
    );
    node.jit_proof = require_proof("node --jitless", &proof, "true");
}

fn prove_node_jit(node: &mut EngineSpec) {
    let source = "function hot(x) { return x + 1; } for (let i = 0; i < 100000; i++) hot(i);";
    let arguments = ["--trace-opt", "--no-concurrent-recompilation", "-e", source];
    node.jit_proof_command = std::iter::once(node.executable.display().to_string())
        .chain(arguments.iter().map(|argument| (*argument).to_string()))
        .collect();
    let proof = capture(&node.executable, &arguments, &node.env);
    node.jit_proof = require_proof("Node optimizing JIT", &proof, "completed compiling");
    node.jit_mode = "enabled-and-probed";
}

pub(crate) fn bun_engine(options: &Options) -> EngineSpec {
    let mut bun_env = BTreeMap::new();
    bun_env.insert(
        "BUN_JSC_useJIT".into(),
        if options.jit_mode == JitMode::NoJit {
            "0"
        } else {
            "1"
        }
        .into(),
    );
    let mut bun = spec("bun", &options.bun, vec![], bun_env);
    bun.version = version(&bun.executable, &["--version"], &bun.env);
    let mut proof_env = bun.env.clone();
    proof_env.insert("BUN_JSC_dumpOptions".into(), "1".into());
    let proof = capture(
        &bun.executable,
        &["-e", "console.log(Bun.version)"],
        &proof_env,
    );
    bun.jit_proof_command = vec!["BUN_JSC_dumpOptions=1".into()];
    bun.jit_proof_command.extend([
        bun.executable.display().to_string(),
        "-e".into(),
        "console.log(Bun.version)".into(),
    ]);
    if options.jit_mode == JitMode::NoJit {
        bun.jit_proof_command.insert(0, "BUN_JSC_useJIT=0".into());
        bun.jit_proof = require_proof("BUN_JSC_useJIT=0 + JSC option dump", &proof, "useJIT=false");
    } else {
        bun.jit_proof_command.insert(0, "BUN_JSC_useJIT=1".into());
        bun.jit_proof = require_proof("Bun JSC optimizing JIT", &proof, "useJIT=true");
        bun.jit_mode = "enabled-and-probed";
    }
    bun
}

pub(crate) fn quickjs_engine(options: &Options) -> EngineSpec {
    // `--std` exposes the `std` and `os` modules the JetStream prelude reads files through.
    let mut qjs = spec(
        "quickjs",
        &options.qjs,
        vec!["--std".into()],
        BTreeMap::new(),
    );
    qjs.version = version(&qjs.executable, &["--version"], &qjs.env);
    qjs.jit_proof_command = vec![qjs.executable.display().to_string(), "--version".into()];
    qjs.jit_proof =
        "QuickJS qjs executes bytecode in its interpreter; binary version and SHA-256 are recorded"
            .into();
    qjs
}

pub(crate) fn quench_engine(options: &Options) -> EngineSpec {
    prove_mode(options, quench_at(options, "quench", &options.quench))
}

fn quench_at(options: &Options, name: &'static str, path: &Path) -> EngineSpec {
    let jit_enabled = options.jit_mode == JitMode::Jit;
    let argv = if jit_enabled {
        Vec::new()
    } else {
        vec!["--no-jit".into()]
    };
    let environment = quench_environment(options);
    let mut quench = spec(name, path, argv, environment);
    let execution_tier = if jit_enabled { "JIT" } else { "interpreter" };
    quench.version = format!(
        "Quench shared-VM {execution_tier} build; package {}",
        env!("CARGO_PKG_VERSION")
    );
    if jit_enabled {
        quench.jit_proof_command = vec![quench.executable.display().to_string()];
        quench.jit_mode = "enabled-by-default";
        quench.jit_proof = default_jit_proof(options);
    } else {
        quench.jit_proof_command = interpreter_probe::command(&quench);
    }
    quench
}

fn default_jit_proof(options: &Options) -> String {
    let proof = if options.jit_diagnostics {
        "the measured Quench process is launched with the default JIT and opt-in JavaScript/WebAssembly JIT counters; diagnostic-only, not for qualification".into()
    } else {
        "the measured Quench process is launched with the default JIT".into()
    };
    with_experiment_notes(options, proof)
}

/// The environment of a Quench run: the trace switch for diagnostics and the experiment
/// switch with each experiment the options select.
fn quench_environment(options: &Options) -> BTreeMap<String, String> {
    let mut environment = BTreeMap::new();
    if options.jit_diagnostics {
        environment.insert("QUENCH_TRACE".into(), "wasm-jit,js-jit".into());
    }
    let experiments: Vec<String> = [
        options
            .jit_wasm_selective
            .then(|| SELECTIVE_HANDOFF_CONFIG.on_value.into()),
        options.jit_wasm_root_only.then(|| "wasm-root-only".into()),
        options
            .jit_wasm_root_first
            .then(|| "wasm-root-first".into()),
        options
            .jit_wasm_root
            .map(|root| format!("wasm-root={root}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !experiments.is_empty() {
        environment.insert(QUENCH_DEV.into(), experiments.join(","));
    }
    environment
}

/// The JIT proof of a Quench run with the experiment `options` selects, noted after `proof`.
pub(crate) fn with_experiment_notes(options: &Options, proof: String) -> String {
    let mut proof = proof;
    if let Some(root) = options.jit_wasm_root {
        proof = format!(
            "{}; bounded experimental root compilation selected residual function {root} via QUENCH_DEV=wasm-root; not qualification mode",
            proof
        );
    }
    if options.jit_wasm_root_only {
        proof = format!(
            "{}; strict experimental single-root compilation enabled with QUENCH_DEV=wasm-root-only; hot callees remain interpreted; not qualification mode",
            proof
        );
    }
    if options.jit_wasm_root_first {
        proof = format!(
            "{}; experimental root-first tiering enabled with QUENCH_DEV=wasm-root-first; starts with the selected root and promotes hot fallback callees; not qualification mode",
            proof
        );
    }
    if options.jit_wasm_selective {
        proof = format!(
            "{}; opt-in selective Wasm hot-root tiering enabled with QUENCH_DEV=wasm-selective; not qualification mode",
            proof
        );
    }
    proof
}

pub(crate) fn prepare_quench_pair(options: &Options) -> Vec<EngineSpec> {
    quench_pair_specs(options).into_iter().map(|engine| prove_mode(options, engine)).collect()
}

fn prove_mode(options: &Options, mut engine: EngineSpec) -> EngineSpec {
    if options.jit_mode == JitMode::NoJit {
        interpreter_probe::prove(&mut engine);
    }
    engine
}

/// Both commands are determined before either probe executes.
pub(super) fn quench_pair_specs(options: &Options) -> [EngineSpec; 2] {
    let peer = options.quench_peer.as_ref().expect("pair mode has a peer");
    [
        quench_at(options, "quench_baseline", &options.quench),
        quench_at(options, "quench_candidate", peer),
    ]
}

pub(crate) fn spec(
    name: &'static str,
    path: &Path,
    argv: Vec<String>,
    env: BTreeMap<String, String>,
) -> EngineSpec {
    let executable = resolve_executable(path).unwrap_or_else(|error| fail(&error));
    let sha = sha256(&executable)
        .unwrap_or_else(|| fail(&format!("cannot hash {}", executable.display())));
    EngineSpec {
        name,
        executable,
        argv,
        env: measurement_environment(env),
        version: String::new(),
        jit_mode: match name {
            "node" | "bun" => "disabled-and-probed",
            _ => "interpreter",
        },
        jit_proof_command: Vec::new(),
        jit_proof: String::new(),
        executable_sha256: sha,
        webassembly: false,
    }
}
