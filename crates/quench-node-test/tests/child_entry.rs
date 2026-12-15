use std::{process::Command, time::Duration};
#[path = "child_entry/abort_signals.rs"]
mod abort_signals;
#[path = "child_entry/assertions_gc.rs"]
mod assertions_gc;
#[path = "child_entry/async_hooks.rs"]
mod async_hooks;
#[path = "child_entry/buffer_construction.rs"]
mod buffer_construction;
#[path = "child_entry/buffer_mutation.rs"]
mod buffer_mutation;
#[path = "child_entry/child_ipc.rs"]
mod child_ipc;
#[path = "child_entry/child_spawn_options.rs"]
mod child_spawn_options;
#[path = "child_entry/child_stdin.rs"]
mod child_stdin;
#[path = "child_entry/child_stdout_pipes.rs"]
mod child_stdout_pipes;
#[path = "child_entry/class_private_members.rs"]
mod class_private_members;
#[path = "child_entry/commonjs_cache.rs"]
mod commonjs_cache;
#[path = "child_entry/commonjs_namespaces.rs"]
mod commonjs_namespaces;
#[path = "child_entry/console_cli.rs"]
mod console_cli;
#[path = "child_entry/crypto_jobs.rs"]
mod crypto_jobs;
#[path = "child_entry/dns_lookup.rs"]
mod dns_lookup;
#[path = "child_entry/error_stacks.rs"]
mod error_stacks;
#[path = "child_entry/esm_modules.rs"]
mod esm_modules;
#[path = "child_entry/eval_sources.rs"]
mod eval_sources;
#[path = "child_entry/event_emitters.rs"]
mod event_emitters;
#[path = "child_entry/event_listeners.rs"]
mod event_listeners;
#[path = "child_entry/exec_child_process.rs"]
mod exec_child_process;
#[path = "child_entry/fs_metadata.rs"]
mod fs_metadata;
#[path = "child_entry/fs_read.rs"]
mod fs_read;
#[path = "child_entry/fs_watchers.rs"]
mod fs_watchers;
#[path = "child_entry/fs_write_vfs.rs"]
mod fs_write_vfs;
#[path = "child_entry/function_names.rs"]
mod function_names;
#[path = "child_entry/http_protocol.rs"]
mod http_protocol;
#[path = "child_entry/inspection.rs"]
mod inspection;
#[path = "child_entry/module_loader.rs"]
mod module_loader;
#[path = "child_entry/module_resolution.rs"]
mod module_resolution;
#[path = "child_entry/net_servers.rs"]
mod net_servers;
#[path = "child_entry/net_sockets.rs"]
mod net_sockets;
#[path = "child_entry/os_facts.rs"]
mod os_facts;
#[path = "child_entry/process_capture.rs"]
mod process_capture;
#[path = "child_entry/process_exit.rs"]
mod process_exit;
#[path = "child_entry/process_facts.rs"]
mod process_facts;
#[path = "child_entry/process_signals.rs"]
mod process_signals;
#[path = "child_entry/process_warnings.rs"]
mod process_warnings;
#[path = "child_entry/recursive_watchers.rs"]
mod recursive_watchers;
#[path = "child_entry/runtime_policy.rs"]
mod runtime_policy;
#[path = "child_entry/stat_watchers.rs"]
mod stat_watchers;
#[path = "child_entry/streams.rs"]
mod streams;
#[path = "child_entry/string_encodings.rs"]
mod string_encodings;
#[path = "child_entry/structured_clone.rs"]
mod structured_clone;
#[path = "child_entry/sync_child_output.rs"]
mod sync_child_output;
#[path = "child_entry/tcp_sockets.rs"]
mod tcp_sockets;
#[path = "child_entry/text_decoders.rs"]
mod text_decoders;
#[path = "child_entry/timers.rs"]
mod timers;
#[path = "child_entry/tls_contexts.rs"]
mod tls_contexts;
#[path = "child_entry/tls_sessions.rs"]
mod tls_sessions;
#[path = "child_entry/tracing.rs"]
mod tracing;
#[path = "child_entry/zlib_streams.rs"]
mod zlib_streams;

type NodePair = [quench_node_test::case_process::CaseObservation; 2];

fn compare_node_stream_source(source: &str) -> NodePair {
    compare_node_source_with_args(source, &[])
}

fn compare_node_source_with_args(source: &str, flags: &[&str]) -> NodePair {
    compare_node_source_within(source, flags, Duration::from_secs(15))
}

fn compare_node_source_within(source: &str, flags: &[&str], timeout: Duration) -> NodePair {
    compare_node_command(
        |command| {
            command.args(flags).args(["-e", source]);
        },
        timeout,
    )
}

/// Runs the command built by `configure` under Node and under the shared worker, then asserts
/// that both exit cleanly and print the same stdout.
fn compare_node_command(configure: impl Fn(&mut Command), timeout: Duration) -> NodePair {
    let observations = observe_node_pair(configure, timeout);
    assert_node_pair_matches(&observations);
    observations
}

/// The command that runs `executable`: Node itself, or the shared worker with its runner env set.
fn runner_command(executable: &str) -> Command {
    let mut command = Command::new(executable);
    if executable != "node" {
        command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
    }
    command
}

fn observe_node_pair(configure: impl Fn(&mut Command), timeout: Duration) -> NodePair {
    ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = runner_command(executable);
        configure(&mut command);
        quench_node_test::case_process::observe_command(command, timeout).unwrap()
    })
}

fn assert_node_pair_matches(observations: &NodePair) {
    for observation in observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(
            observation.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

/// Runs the entry file under Node and under the shared worker: each run must exit 0, print
/// `stdout` and leave stderr empty.
fn assert_entry_prints(entry: &std::path::Path, timeout: Duration, stdout: &[u8]) {
    for observation in observe_node_pair(
        |command| {
            command.arg(entry);
        },
        timeout,
    ) {
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert_eq!(observation.stdout, stdout);
        assert!(observation.stderr.is_empty());
    }
}

fn tls_peer_first_line(
    child: &mut std::process::Child,
) -> (std::io::BufReader<std::process::ChildStdout>, String) {
    use std::io::{BufRead, BufReader};
    let stdout = child.stdout.take().unwrap();
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        let mut stdout = BufReader::new(stdout);
        let mut line = String::new();
        let result = stdout.read_line(&mut line);
        let _ = send.send((stdout, line, result));
    });
    let result = receive.recv_timeout(Duration::from_secs(5));
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    reader.join().unwrap();
    let (stdout, line, result) =
        result.expect("TLS peer did not announce its port before the startup deadline");
    result.expect("TLS peer stdout failed");
    (stdout, line)
}

#[cfg(target_os = "linux")]
const PROCESS_MEMORY_SOURCE: &str = r#"
const fs=require('node:fs'),os=require('node:os'),assert=require('node:assert'),processModule=require('node:process'),out=[];
const physical=os.totalmem();
for(const name of ['availableMemory','constrainedMemory']){
 const fn=processModule[name],descriptor=Object.getOwnPropertyDescriptor(processModule,name);
 out.push([name,fn.name,fn.length,Object.getOwnPropertyNames(fn),descriptor.writable,descriptor.enumerable,descriptor.configurable]);
 const value=Reflect.apply(fn,{unrelated:true},[{valueOf(){throw Error('argument coercion')}}]);
 assert(Number.isFinite(value)&&value>=0);
 if(name==='availableMemory')assert(value<=physical);
 else out.push(['constraint',value]);
 assert.throws(()=>Reflect.construct(fn,[]),TypeError);
}
const original=fs.readFileSync;fs.readFileSync=()=>{throw Error('public fs hook')};
try{assert.strictEqual(typeof processModule.availableMemory(),'number');assert.strictEqual(typeof processModule.constrainedMemory(),'number');out.push('native facts')}finally{fs.readFileSync=original}
console.log(JSON.stringify(out));
"#;

fn compare_node_file_source_with_args(source: &str, flags: &[&str]) {
    let directory = tempfile::tempdir().unwrap();
    let fixture = directory.path().join("test.cjs");
    std::fs::write(&fixture, source).unwrap();
    let observations = observe_node_pair(
        |command| {
            command.args(flags).arg(&fixture);
        },
        Duration::from_secs(15),
    );
    assert_node_pair_matches(&observations);
}

/// The buffer/library ordering parity script: each case reads files before anything
/// touches `Buffer`, then observes the result.
const BUFFER_PARITY_SCRIPT: &str = r#"// Usage: node parity.cjs <case>. Each case reads files before touching Buffer, then observes.
const fs = require('fs');
const path = require('path');
const dir = __dirname;
const out = [];
const log = (...a) => out.push(a.map(v => typeof v === 'string' ? v : JSON.stringify(v)).join(' '));
const desc = (o, k) => { const d = Object.getOwnPropertyDescriptor(o, k); return d && ['value' in d ? 'data' : 'acc', d.enumerable, d.configurable, d.writable].join(','); };
const c = process.argv[2];
// Node's library loads internal/buffer.js without buffer.js for streams and encodings.
if (c === 'stream-first') require('stream');
const a = fs.readFileSync(path.join(dir, 'small.bin'));
const b = fs.readFileSync(path.join(dir, 'big.bin'));
const t = fs.readFileSync(path.join(dir, 'tiny.bin'));
const p = Object.getPrototypeOf(a);
if (c === 'keys') {
  log('ownKeys', Reflect.ownKeys(p).map(String));
  log('keys', Object.keys(p));
} else if (c === 'proto') {
  log(p === Object.getPrototypeOf(b), p === Object.getPrototypeOf(t), Object.getPrototypeOf(p) === Uint8Array.prototype);
  log(p === Buffer.prototype, a instanceof Buffer, a.constructor === Buffer);
} else if (c === 'ctor-first') {
  log(a.constructor === Buffer, a.constructor.name, p.constructor.name);
} else if (c === 'pool') {
  log(a.byteLength, a.buffer.byteLength, a.byteOffset % 8, b.buffer.byteLength, b.byteOffset, t.buffer.byteLength);
  log(a.buffer === t.buffer, (t.byteOffset - a.byteOffset));
  const x = Buffer.allocUnsafe(10);
  log(x.buffer === a.buffer, x.byteOffset - t.byteOffset);
  try { a.buffer.transfer(); log('transferred'); } catch (e) { log('transfer', e.name); }
} else if (c === 'inspect') {
  log(require('util').inspect(t).slice(0, 12));
  log(t.toString('hex').length, desc(p, 'parent'), desc(p, 'toString'), desc(p, 'constructor'));
} else if (c === 'desc-first') {
  log(desc(p, 'parent'), desc(p, 'offset'), desc(p, 'readUInt8'), desc(p, Symbol.for('nodejs.util.inspect.custom')));
  log(Reflect.ownKeys(p).length);
} else if (c === 'write-first') {
  p.toString = function () { return 'mine'; };
  log(a.toString(), Buffer.from('x').toString(), Object.keys(p).indexOf('toString'));
} else if (c === 'delete-first') {
  delete p.toString;
  log(typeof a.toString, Object.keys(p).includes('toString'), String(Object.getOwnPropertyNames(p).length));
} else if (c === 'define-first') {
  Object.defineProperty(p, 'swap16', { value: 1, writable: false, enumerable: false, configurable: true });
  log(desc(p, 'swap16'), Buffer.prototype.swap16, Object.keys(p).length);
} else if (c === 'buffer-first') {
  log(typeof Buffer.alloc, Buffer.prototype === p, Reflect.ownKeys(p).length, a.readUInt8(0) === a[0]);
} else if (c === 'parent') {
  log(a.parent === a.buffer, b.offset === b.byteOffset);
} else if (c === 'freeze') {
  Object.freeze(p);
  log(Object.isFrozen(p), typeof p.toString, Reflect.ownKeys(p).length);
} else if (c === 'forin') {
  const ks = []; for (const k in t) if (!/^\d+$/.test(k)) ks.push(k);
  log(ks.length, ks.slice(0, 3), ks.slice(-3));
} else if (c === 'stream-first') {
  log(typeof a.readUInt8, a.toString('hex', 0, 4), p === Buffer.prototype, Reflect.ownKeys(p).length);
} else if (c === 'sym') {
  const s = Symbol.for('nodejs.util.inspect.custom');
  log(typeof t[s], s in p, Object.getOwnPropertySymbols(p).map(String));
}
console.log(out.join('\n'));
"#;

fn buffer_parity_directory() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("parity.cjs"), BUFFER_PARITY_SCRIPT).unwrap();
    // Below Node's unpooled size, above it, and within the heap-buffer size.
    let pattern =
        |length: u32, modulus: u32| (0..length).map(|i| (i % modulus) as u8).collect::<Vec<_>>();
    std::fs::write(directory.path().join("small.bin"), pattern(7684, 251)).unwrap();
    std::fs::write(directory.path().join("big.bin"), pattern(100_000, 241)).unwrap();
    std::fs::write(directory.path().join("tiny.bin"), pattern(50, 256)).unwrap();
    directory
}

fn run_quench(entry: &std::path::Path, args: &[&str]) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_run-parallel"));
    command
        .arg(entry)
        .args(args)
        .env(quench::shared_run::CHILD_RUNNER_ENV, "1");
    let result =
        quench_node_test::case_process::observe_command(command, Duration::from_secs(20)).unwrap();
    assert_eq!(
        result.exit_code,
        Some(0),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8_lossy(&result.stdout).into_owned()
}
