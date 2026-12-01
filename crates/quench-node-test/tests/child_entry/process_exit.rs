//! Node child-process conformance tests: process exit.

use super::*;

#[test]
fn fatal_source_excerpts_use_compiler_snapshots_and_commonjs_origins() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("rewritten.cjs");
    let source = "require('fs').writeFileSync(__filename,'rewritten after compilation');\nthrow new Error('source snapshot');\n";
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        std::fs::write(&path, source).unwrap();
        let mut command = Command::new(executable);
        command.arg(&path);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(observation.exit_code, Some(1));
        assert!(observation.stdout.is_empty());
    }
    let diagnostics =
        observations.map(|observation| String::from_utf8(observation.stderr).unwrap());
    assert_eq!(
        diagnostics[0].lines().take(3).collect::<Vec<_>>(),
        diagnostics[1].lines().take(3).collect::<Vec<_>>()
    );
    for diagnostic in &diagnostics {
        assert!(diagnostic.contains("Error: source snapshot"));
    }
    let location = format!("{}:2:", path.display());
    let positions = diagnostics.each_ref().map(|diagnostic| {
        diagnostic.lines().find_map(|line| {
            line.find(&location)
                .map(|start| line[start..].trim_end_matches(')').to_owned())
        })
    });
    assert!(positions[0].is_some());
    assert_eq!(positions[0], positions[1]);
}

fn assert_observations_agree(
    observations: &[quench_node_test::case_process::CaseObservation; 2],
    value: &str,
) {
    assert_eq!(
        observations[0].exit_code, observations[1].exit_code,
        "{value}"
    );
    assert_eq!(observations[0].stdout, observations[1].stdout, "{value}");
}

#[test]
fn really_exit_coerces_int32_and_skips_guest_exit_handlers() {
    for value in [
        "undefined",
        "7.9",
        "'7'",
        "true",
        "NaN",
        "4294967298",
        "Symbol()",
        "1n",
        "({valueOf(){console.log('coerce');throw Error('marker')}})",
    ] {
        let source = format!(
            "process.on('exit',()=>console.log('must-not-emit'));console.log('before');process.reallyExit({value});console.log('must-not-return');"
        );
        let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
            let mut command = Command::new(executable);
            command.args(["-e", &source]);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                .unwrap()
        });
        for observation in &observations {
            assert!(!observation.timed_out);
            assert!(observation.signal.is_none());
            assert!(
                observation.stderr.is_empty(),
                "{}",
                String::from_utf8_lossy(&observation.stderr)
            );
        }
        assert_observations_agree(&observations, value);
    }
}

#[test]
fn before_exit_restarts_referenced_work_and_precedes_exit() {
    const SOURCE: &str = r#"
const result=[];let visits=0;process.on('beforeExit',code=>{result.push(['beforeExit',code]);if(visits++===0)setImmediate(()=>result.push(['immediate']));});process.on('exit',code=>{result.push(['exit',code]);console.log(JSON.stringify(result))});
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn before_exit_routes_original_exceptions_before_restarting_work() {
    const SOURCE: &str = r#"
const marker={get stack(){throw 'handled stack read'}},result=[];let calls=0;
process.on('beforeExit',()=>{result.push('before');if(calls++===0)throw marker});
process.on('uncaughtException',error=>{result.push(error===marker);setImmediate(()=>result.push('immediate'))});
process.on('exit',()=>console.log(JSON.stringify(result)));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn fatal_before_exit_errors_retain_diagnostics_and_final_exit_status() {
    for status in [0, 7] {
        let source = format!(
            "process.on('exit',()=>{{process.exitCode={status}}});process.on('beforeExit',()=>{{throw new Error('before-exit-marker')}})"
        );
        for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
            let mut command = Command::new(executable);
            command.args(["-e", &source]);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            let observation =
                quench_node_test::case_process::observe_command(command, Duration::from_secs(5))
                    .unwrap();
            assert!(!observation.timed_out);
            assert_eq!(
                observation.exit_code,
                Some(status),
                "{}",
                String::from_utf8_lossy(&observation.stderr)
            );
            assert!(observation.stdout.is_empty());
            assert!(
                String::from_utf8_lossy(&observation.stderr).contains("Error: before-exit-marker")
            );
        }
    }
}

#[test]
fn fatal_promise_rejections_preserve_original_stack_and_intrinsic_wrapper() {
    for mode in ["throw", "strict"] {
        for primitive in [false, true] {
            let source = if primitive {
                "globalThis.Error=function(){throw 'constructor-poison'};Promise.reject('primitive-rejection-marker');"
            } else {
                "const error=new Error('original-rejection-marker');error.stack='Error: original-rejection-marker\\n    at preserved-origin';globalThis.Error=function(){throw 'constructor-poison'};Promise.reject(error);"
            };
            for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
                let mut command = Command::new(executable);
                command.arg(format!("--unhandled-rejections={mode}")).args([
                    "--no-warnings",
                    "-e",
                    source,
                ]);
                if executable != "node" {
                    command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
                }
                let observation = quench_node_test::case_process::observe_command(
                    command,
                    Duration::from_secs(10),
                )
                .unwrap();
                assert!(!observation.timed_out);
                assert_eq!(observation.exit_code, Some(1));
                assert_eq!(observation.signal, None);
                assert!(observation.stdout.is_empty());
                let stderr = String::from_utf8_lossy(&observation.stderr);
                let marker = if primitive {
                    "primitive-rejection-marker"
                } else {
                    "original-rejection-marker"
                };
                assert!(stderr.contains(marker), "{executable}: {stderr}");
                assert!(
                    !stderr.contains("constructor-poison"),
                    "{executable}: {stderr}"
                );
                if !primitive {
                    assert!(
                        stderr.contains("at preserved-origin"),
                        "{executable}: {stderr}"
                    );
                }
            }
        }
    }
    const SOURCE: &str = r#"
const OriginalError=Error,assert=require('assert');
globalThis.Error=function(){throw 'constructor-poison'};
process.on('uncaughtException',(error,origin)=>{
 assert(error instanceof OriginalError);
 assert.strictEqual(origin,'unhandledRejection');
 console.log(JSON.stringify([error.name,error.code,error.message,Object.keys(error)]));
});
Promise.reject('primitive-rejection-marker');
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args([
            "--unhandled-rejections=throw",
            "--no-warnings",
            "-e",
            SOURCE,
        ]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(10)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn async_process_exit_preserves_requested_status_and_stops_rejection_dispatch() {
    compare_node_stream_source(
        r#"
'use strict';
const {spawnSync}=require('node:child_process');
const output=[];
for(const operation of ['exit','reallyExit'])for(const code of [0,7]) {
 const source=`process.on('exit',code=>console.log('exit',code));process.on('unhandledRejection',()=>console.log('unexpected rejection'));Promise.resolve().then(async()=>{process.nextTick(()=>console.log('unexpected tick'));process.${operation}(${code});});`;
 const result=spawnSync(process.execPath,['-e',source],{encoding:'utf8'});
 output.push([operation,code,result.status,result.signal,result.stdout,result.stderr]);
}
console.log(JSON.stringify(output));
"#,
    );
}

#[test]
fn text_decoder_unicode_labels_bom_fatal_errors_and_recovery_match_node() {
    compare_node_stream_source(
        r#"
const out=[];
for(const label of ['utf8','utf-16','utf-16be','ascii'])for(const fatal of [false,true])for(const ignoreBOM of [false,true]){
 const decoder=new TextDecoder(label,{fatal,ignoreBOM});
 for(const bytes of [[],[65],[239,187,191,65],[255,254,65,0],[254,255,0,65],[0,216],[0,216,65],[195,40]]){
  try{out.push([label,fatal,ignoreBOM,decoder.encoding,decoder.decode(new Uint8Array(bytes))])}
  catch(e){out.push([label,fatal,ignoreBOM,e.name,e.code,e.message])}
 }
}
for(const label of ['bogus','replacement','iso-2022-cn','\u00a0utf-8\u00a0'])try{new TextDecoder(label)}catch(e){out.push([label,e.name,e.code,e.message])}
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn fatal_source_excerpts_follow_javascript_line_terminators_and_original_file_lines() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source-lines.cjs");
    for separator in ["\n", "\r\n", "\r", "\u{2028}", "\u{2029}"] {
        std::fs::write(&path, format!("void 0;{separator}  missing();")).unwrap();
        let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
            let mut command = Command::new(executable);
            command.arg(&path);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                .unwrap()
        });
        for observation in &observations {
            assert!(!observation.timed_out);
            assert_eq!(observation.exit_code, Some(1));
            assert!(observation.stdout.is_empty());
        }
        let excerpts = observations.each_ref().map(|observation| {
            String::from_utf8_lossy(&observation.stderr)
                .lines()
                .take(4)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        });
        assert_eq!(excerpts[0][1], "  missing();");
        assert_eq!(excerpts[0], excerpts[1]);
    }
}

#[test]
fn process_fatal_handler_exits_preserve_sdk_status_event_suppression_and_explicit_requests() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-fatal-handler-exit.js"),
        &[],
    );
}

#[test]
fn native_exit_listener_accepts_owned_dns_and_crypto_work_without_callbacks() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-exit-work-normal.js"),
        &["--no-warnings"],
    );
}

#[test]
fn native_exit_listener_throw_still_abandons_owned_work_without_callbacks() {
    let source = include_str!("../../node-tests/test-native-exit-work-throw.js");
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = Command::new(executable);
        command.args(["--no-warnings", "-e", source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        let observation =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                .unwrap();
        assert!(!observation.timed_out);
        assert_eq!(observation.exit_code, Some(1));
        assert_eq!(observation.stdout, b"native-exit-work-accepted\n");
        assert!(
            String::from_utf8_lossy(&observation.stderr)
                .contains("Error: native-exit-lifecycle-marker")
        );
    }
}
