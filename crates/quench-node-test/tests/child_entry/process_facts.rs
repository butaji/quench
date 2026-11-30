//! Node child-process conformance tests: process facts.

use super::*;

#[cfg(unix)]
#[test]
fn local_socket_transport_exchanges_raw_bytes_with_an_external_process_and_unlinks_listener() {
    const SOURCE: &str = r#"
const net=require('net'),fs=require('fs'),cp=require('child_process'),assert=require('assert');
const path='/tmp/quench-local-'+process.pid+'.sock';
const server=net.createServer(socket=>{const chunks=[];socket.on('data',chunk=>chunks.push(chunk));socket.on('end',()=>{assert.deepStrictEqual(Buffer.concat(chunks),Buffer.from([0,255,128,65]));socket.end(Buffer.from([1,254,127,66]));});});
server.listen(path,()=>{
 assert.strictEqual(server.address(),path);assert.strictEqual(fs.existsSync(path),true);
 const child=cp.spawn('python3',['-c','import socket,sys;s=socket.socket(socket.AF_UNIX);s.connect(sys.argv[1]);s.sendall(bytes([0,255,128,65]));s.shutdown(socket.SHUT_WR);out=b""\nwhile True:\n data=s.recv(1024)\n if not data:break\n out+=data\nassert out==bytes([1,254,127,66]);s.close()',path],{stdio:'inherit'});
 child.on('exit',code=>{assert.strictEqual(code,0);server.close(()=>{assert.strictEqual(fs.existsSync(path),false);console.log('external local bytes and unlink')});});
});
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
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
fn native_performance_queries_preserve_identity_order_coercion_and_errors() {
    compare_node_stream_source(
        r#"
'use strict';
const {performance:p}=require('perf_hooks');const out=[],log=[];
p.clearMarks();p.clearMeasures();
const a=p.mark('same',{startTime:30}),b=p.mark('same',{startTime:10}),c=p.mark('other',{startTime:20}),m=p.measure('same',{start:5,end:6});
function rows(entries){return entries.map(e=>[e.name,e.entryType,e.startTime,e.duration,e===a,e===b,e===c,e===m]);}
out.push(rows(p.getEntriesByName({toString(){log.push('name');return 'same'}},{toString(){log.push('type');return 'mark'}})));out.push(log);
out.push(rows(p.getEntriesByName('same')));out.push(rows(p.getEntriesByType('mark')));out.push(p.getEntriesByType('unknown').length);
const snapshot=p.getEntriesByName('same','mark');snapshot.length=0;out.push(p.getEntriesByName('same','mark').length);
const surrogate=p.mark('\ud800',{startTime:2});out.push(p.getEntriesByName('\ud800')[0]===surrogate,p.getEntriesByName('\ud801').length);
for(const fn of [()=>p.getEntriesByName(),()=>p.getEntriesByType(),()=>p.getEntriesByName(Symbol('x')),()=>p.getEntriesByType(Symbol('x')),()=>p.getEntries.call({}),()=>p.getEntriesByName.call({},'same')]){try{fn();out.push('accepted')}catch(e){out.push([e.name,e.code||null,e.message]);}}
const brand=Reflect.ownKeys(p).find(key=>typeof key==='symbol'&&key.description==='performance');
out.push(p.getEntries.call(new Proxy(p,{})).length,p.getEntries.call({[brand]:false}).length);
try{p.getEntries.call(Object.create(p))}catch(e){out.push([e.name,e.code,e.message]);}
p.clearMarks();p.clearMeasures();console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn native_buffer_constructor_deprecation_follows_original_vm_filenames_and_process_flags() {
    compare_node_stream_source(
        r#"
'use strict';
const {spawnSync}=require('child_process'),out=[];
for(const filename of ['/a/node_modules/x.js','/a/node_modules/pkg/node_modules/x.js','/a.js','/node_modules/b.js','c:\\a\\node_modules\\b.js','c:\\a.js','node_modules']){
 for(const pending of [false,true]){
  const source=`const vm=require('vm'),warnings=[];process.emitWarning=function(message,type,code){warnings.push([this===process,message,type,code]);};vm.runInNewContext('Buffer(2);new Buffer(2)',{Buffer},{filename:${JSON.stringify(filename)}});console.log(JSON.stringify(warnings));`;
  const result=spawnSync(process.execPath,[...(pending?['--pending-deprecation']:[]),'-e',source],{encoding:'utf8'});
  out.push([filename,pending,result.status,result.signal,result.stdout,result.stderr]);
 }
}
console.log(JSON.stringify(out));
"#,
    );
}

#[cfg(target_os = "linux")]
#[test]
fn process_memory_reports_kernel_constraints_and_native_function_metadata() {
    compare_node_stream_source(PROCESS_MEMORY_SOURCE);
}

#[cfg(target_os = "linux")]
#[test]
fn process_memory_usage_reports_heap_and_external_backing_stores_like_node() {
    compare_node_stream_source(
        r#"
const memoryUsage=process.memoryUsage,descriptor=Object.getOwnPropertyDescriptor(process,'memoryUsage'),out=[];
out.push([memoryUsage.name,memoryUsage.length,Object.keys(memoryUsage),descriptor.writable,descriptor.enumerable,descriptor.configurable,memoryUsage.rss.name]);
const before=memoryUsage();
out.push(Object.keys(before),Object.values(before).every(Number.isSafeInteger));
out.push([before.rss>0,memoryUsage.rss()>0,before.heapTotal>=before.heapUsed,before.heapUsed>0,before.external>=before.arrayBuffers]);
const size=8*1024*1024,buffer=new ArrayBuffer(size),after=memoryUsage();
out.push([after.external-before.external>=size,after.arrayBuffers>=size,buffer.byteLength]);
console.log(JSON.stringify(out));
"#,
    );
}

#[cfg(target_os = "linux")]
#[test]
fn process_memory_constraints_respect_inherited_data_limits() {
    use std::os::unix::process::CommandExt;
    const DATA_LIMIT_BYTES: u64 = 12 * 1024 * 1024 * 1024;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", PROCESS_MEMORY_SOURCE]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        // The lower soft limit applies only to this test child, leaving the runner unchanged.
        unsafe {
            command.pre_exec(|| {
                let mut limit = std::mem::MaybeUninit::<libc::rlimit>::uninit();
                if libc::getrlimit(libc::RLIMIT_DATA, limit.as_mut_ptr()) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                let mut limit = limit.assume_init();
                limit.rlim_cur = limit.rlim_cur.min(DATA_LIMIT_BYTES as libc::rlim_t);
                if libc::setrlimit(libc::RLIMIT_DATA, &limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(15)).unwrap()
    });
    for observation in &observations {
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

#[cfg(unix)]
#[test]
fn os_priority_validation_native_system_errors_and_process_effects_match_node() {
    compare_node_stream_source(
        r#"
const os=require('node:os'),out=[];
const record=f=>{try{out.push(['ok',f()])}catch(e){out.push([e.name,e.message,e.code,e.info,Reflect.ownKeys(e).map(String),e.constructor.name,Object.getPrototypeOf(e).constructor.name])}};
for(const pid of [null,true,false,'foo',{},[],/x/,NaN,Infinity,-Infinity,3.14,2**32,-1,2147483647]){
 record(()=>os.getPriority(pid));record(()=>os.setPriority(pid,0));
}
for(const p of [null,true,'foo',{},[],NaN,Infinity,-Infinity,3.14,2**32,-21,20,undefined])record(()=>os.setPriority(0,p));
const before=os.getPriority();os.setPriority(Math.min(19,before+1));out.push(os.getPriority()===Math.min(19,before+1));
os.setPriority(process.pid,Math.min(19,before+2));out.push(os.getPriority()===Math.min(19,before+2));
const child=require('node:child_process').spawnSync(process.execPath,['-e','console.log(require("node:os").getPriority())'],{encoding:'utf8'});out.push([child.status,child.stdout.trim()===String(Math.min(19,before+2)),child.stderr]);
console.log(JSON.stringify(out));
"#,
    );
}

#[cfg(target_os = "linux")]
#[test]
fn os_priority_changes_are_visible_to_the_kernel_on_the_child_process_pid() {
    struct RunningChild(std::process::Child);
    impl Drop for RunningChild {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let directory = tempfile::tempdir().unwrap();
    let marker = directory.path().join("ready.json");
    let child = Command::new(env!("CARGO_BIN_EXE_run-parallel"))
        .env(quench::shared_run::CHILD_RUNNER_ENV, "1")
        .args(["-e", "const os=require('node:os');const priority=Math.min(19,os.getPriority()+1);os.setPriority(priority);require('node:fs').writeFileSync(process.argv[1],JSON.stringify(priority));setInterval(()=>{},1000)"])
        .arg(&marker)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut child = RunningChild(child);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !marker.exists() {
        assert!(
            child.0.try_wait().unwrap().is_none(),
            "priority child exited before readiness"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "priority child did not become ready"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let expected: i32 = serde_json::from_slice(&std::fs::read(marker).unwrap()).unwrap();
    unsafe {
        *libc::__errno_location() = 0;
    }
    let actual = unsafe { libc::getpriority(libc::PRIO_PROCESS, child.0.id()) };
    assert_eq!(unsafe { *libc::__errno_location() }, 0);
    assert_eq!(actual, expected);
}

#[cfg(target_os = "linux")]
#[test]
fn process_native_cpu_resource_and_rss_facts_use_sdk_validation_and_live_os_data() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-native-metrics.js"),
        &["--expose-internals", "--no-warnings"],
    );
}
