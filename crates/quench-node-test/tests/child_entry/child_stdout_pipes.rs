//! Node child-process conformance tests: child stdout pipes.

use super::*;

#[test]
fn tcp_write_completion_retains_buffers_and_applies_backpressure() {
    let source = r#"const net=require('net'); const result=[];
let sent=0,writes=0,callbacks=0,synchronous=true,pressure=false;
const server=net.createServer(socket=>{let received=0;
 socket.on('data',chunk=>received+=chunk.length);
 socket.on('end',()=>result.push(['received',received===sent]));
 socket.resume();server.close();
}).listen(0,()=>{
 const socket=net.connect(server.address().port,()=>{
  let queued=true;
  for(let index=0;index<64&&queued;index++) {
   writes++;sent+=262144;
   queued=socket.write(Buffer.alloc(262144,7),()=>{
    callbacks++;if(synchronous)result.push(['unexpected-sync']);
    if(callbacks===writes){result.push(['callbacks',true]);socket.end();}
   });
  }
  pressure=!queued; result.push(['pressure',pressure]);
  synchronous=false;gc();
 });
});
process.on('exit',()=>console.log(JSON.stringify(result.map(value=>JSON.stringify(value)).sort())));
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["--expose-gc", "-e", source]);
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
#[cfg(unix)]
fn child_stdio_specs_match_node_pipe_ignore_inherit_and_descriptors() {
    let source = r#"const {spawn}=require('child_process');const results=[];
const cases=[['pipe','pipe','pipe'],['inherit','pipe','ignore'],[0,'pipe','ignore'],[{fd:0},'pipe','ignore'],'ignore'];
let index=0;function next(){if(index===cases.length){console.log(JSON.stringify(results));return;}
const stdio=cases[index++];const child=spawn(process.execPath,['-e',`let input='';process.stdin.setEncoding('utf8');process.stdin.on('data',chunk=>input+=chunk);process.stdin.on('end',()=>console.log('input:'+input));`],{stdio});
const record=[child.stdin===null,child.stdout===null,child.stderr===null,child.stdio.map(stream=>stream===null)];let output='';
child.stdout?.on('data',chunk=>output+=chunk);if(child.stdin)child.stdin.end('piped');
child.on('error',error=>{throw error});child.on('close',(code,signal)=>{record.push(code,signal,output);results.push(record);next()});}next();
"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        let (reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
        std::io::Write::write_all(&mut writer, b"inherited").unwrap();
        drop(writer);
        let input: std::os::fd::OwnedFd = reader.into();
        command.stdin(std::process::Stdio::from(input));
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
fn readable_pipe_matches_node_stdio_lifetime_and_captured_end_option() {
    let source = r#"const {Readable,Writable}=require('stream');const events=[];
const stdoutEnd=process.stdout.end,stdoutDestroy=process.stdout.destroy;
process.stdout.end=()=>events.push('stdout-end');process.stdout.destroy=()=>events.push('stdout-destroy');
const stderrEnd=process.stderr.end,stderrDestroy=process.stderr.destroy;
process.stderr.end=()=>events.push('stderr-end');process.stderr.destroy=()=>events.push('stderr-destroy');
const out=Readable.from(['stdio-pipe\n']),err=Readable.from(['stderr-pipe\n']);out.pipe(process.stdout);err.pipe(process.stderr);
let content='';const target=new Writable({autoDestroy:false,write(chunk,encoding,callback){content+=chunk;callback()}});
const options={get end(){events.push('option');return false}};const input=Readable.from(['kept']);input.pipe(target,options);
Object.defineProperty(options,'end',{value:true});
setImmediate(()=>setImmediate(()=>{events.push(['target',content,target.writableEnded,target.destroyed]);
process.stdout.end=stdoutEnd;process.stdout.destroy=stdoutDestroy;process.stderr.end=stderrEnd;process.stderr.destroy=stderrDestroy;
console.log(JSON.stringify(events));}));"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", source]);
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
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
    assert_eq!(observations[0].stderr, observations[1].stderr);
}

#[cfg(unix)]
#[test]
fn child_stdio_stream_forwarding_matches_node_pipe_ownership() {
    const SOURCES: [&str; 2] = [
        r#"
const assert=require('assert'),{spawn}=require('child_process');
const sink=spawn('cat',{stdio:['pipe','pipe','inherit']});
const first=spawn('cat',{stdio:['pipe',sink.stdin,'inherit']});
const second=spawn('cat',{stdio:['pipe',sink.stdin,'inherit']});
let output='';sink.stdout.setEncoding('utf8');
sink.stdout.once('data',chunk=>{assert.strictEqual(chunk,'first\n');output+=chunk;
second.stdin.end('second\n');sink.stdout.once('data',chunk=>{assert.strictEqual(chunk,'second\n');output+=chunk;
sink.stdin.end('direct\n');sink.stdout.once('data',chunk=>{assert.strictEqual(chunk,'direct\n');output+=chunk;});});});
sink.on('close',code=>{assert.strictEqual(code,0);assert.strictEqual(output,'first\nsecond\ndirect\n');console.log('complete');});
first.stdin.end('first\n');
"#,
        r#"
const assert=require('assert'),{spawn}=require('child_process');
const source=spawn('cat',{stdio:['pipe','pipe','inherit']});
const head=spawn('head',['-n1'],{stdio:[source.stdout,'pipe','inherit']});
let first='',rest='';head.stdout.setEncoding('utf8');head.stdout.on('data',chunk=>first+=chunk);
head.on('exit',()=>{source.stdout.setEncoding('utf8');source.stdout.on('data',chunk=>rest+=chunk);source.stdin.end('rest\n');source.stdout.resume();});
source.on('close',code=>{assert.strictEqual(code,0);assert.strictEqual(first,'first\n');assert.strictEqual(rest,'rest\n');console.log('complete');});
source.stdin.write('first\n');
"#,
    ];
    for source in SOURCES {
        for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
            let mut command = Command::new(executable);
            command.args(["-e", source]);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            let observation =
                quench_node_test::case_process::observe_command(command, Duration::from_secs(10))
                    .unwrap();
            assert!(
                !observation.timed_out,
                "{executable}: {}",
                String::from_utf8_lossy(&observation.stderr)
            );
            assert_eq!(
                observation.exit_code,
                Some(0),
                "{executable}: {}",
                String::from_utf8_lossy(&observation.stderr)
            );
            assert_eq!(observation.stdout, b"complete\n");
            assert!(observation.stderr.is_empty());
        }
    }
}

#[test]
fn legacy_pipe_close_and_throwing_completion_match_node_without_destroying_readables() {
    const SOURCE: &str = r#"
const {Stream,Readable}=require('stream');
const observations=[];
for(const modern of [false,true])for(const event of ['end','close']){
 const source=modern?new Readable({read(){}}):new Stream();source.readable=true;
 const destination=new Stream();destination.writable=true;destination.write=()=>true;
 const calls=[];destination.end=()=>calls.push('end');destination.destroy=()=>calls.push('destroy');
 source.pipe(destination);const before=[source.listeners('end').length,source.listeners('close').length];
 source.emit(event);source.emit('close');
 observations.push([modern,event,calls,before,source.listeners('end').length,source.listeners('close').length]);
}
for(const event of ['end','close']){
 const source=new Stream(),destination=new Stream(),marker={event};let calls=0;
 source.readable=true;destination.writable=true;destination.write=()=>true;
 destination.end=destination.destroy=()=>{calls++;throw marker};source.pipe(destination);
 let same=false;try{source.emit(event)}catch(error){same=error===marker}
 source.emit('close');observations.push([event,same,calls,source.listeners('close').length]);
}
let gets=0;const source=new Stream(),destination=new Stream();source.readable=true;destination.writable=true;
 destination._isStdio=true;destination.write=()=>true;destination.end=destination.destroy=()=>{throw Error('stdio completion')};
 source.pipe(destination,{get end(){gets++;return true}});source.emit('end');source.emit('close');
observations.push([gets,process.stdout._isStdio,process.stderr._isStdio]);
console.log(JSON.stringify(observations));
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
fn native_net_delivery_gates_preserve_connection_before_bytes_and_write_completion() {
    compare_node_stream_source(
        r#"
const net=require('net');const log=[];let connected=false,accepted=false,writeAfterConnect=false,readAfterAccept=false;
const server=net.createServer(socket=>{accepted=true;socket.on('data',chunk=>{readAfterAccept=accepted;socket.end(chunk)});});
server.listen(0,'127.0.0.1',()=>{const socket=net.connect(server.address().port,'127.0.0.1');let text='';socket.on('connect',()=>{connected=true});socket.write('queued-before-connect',()=>{writeAfterConnect=connected});socket.on('data',chunk=>text+=chunk);socket.on('close',()=>server.close(()=>console.log(JSON.stringify([text,writeAfterConnect,readAfterAccept]))));});
"#,
    );
}

#[test]
fn stream_once_readable_pipe_preserves_original_resume_calls_and_completion() {
    compare_node_stream_source(
        r#"
'use strict';
const {Readable,Writable}=require('stream'),out=[];
for(const placement of ['before','after']){
 const result={placement,readable:0,finish:0,data:'',resumes:0};out.push(result);
 const source=new Readable({read(){}}),destination=new Writable({write(chunk,encoding,callback){result.data+=chunk;callback();}});
 const resume=source.resume;source.resume=function(...args){result.resumes++;return resume.apply(this,args);};
 if(placement==='before')source.once('readable',()=>result.readable++);
 source.pipe(destination);for(const chunk of ['foo','bar','baz',null])source.push(chunk);
 if(placement==='after')source.once('readable',()=>result.readable++);
 destination.on('finish',()=>result.finish++);
}
process.on('exit',()=>console.log(JSON.stringify(out)));
"#,
    );
}

#[cfg(unix)]
#[test]
fn write_sync_reports_partial_nonblocking_pipe_progress_and_kernel_errors() {
    let directory = tempfile::tempdir().unwrap();
    let fifo = directory.path().join("pipe");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let source = format!(
        r#"
const fs=require('node:fs'),assert=require('node:assert'),fd=fs.openSync({},fs.constants.O_RDWR|fs.constants.O_NONBLOCK);
try {{
 const buffer=Buffer.alloc(1024*1024,90),count=fs.writeSync(fd,buffer);
 assert(count>0&&count<buffer.length);
 let failure;try{{fs.writeSync(fd,buffer)}}catch(error){{failure=error;}}
 assert.strictEqual(failure.code,'EAGAIN');assert.strictEqual(failure.syscall,'write');assert.strictEqual(failure.path,undefined);
 const result=Buffer.alloc(count);assert.strictEqual(fs.readSync(fd,result,0,count,null),count);assert(result.every(value=>value===90));
 console.log('partial',typeof count,failure.code,failure.syscall,result.length===count);
}}finally{{fs.closeSync(fd)}}
"#,
        serde_json::to_string(&fifo.to_string_lossy()).unwrap()
    );
    compare_node_stream_source(&source);
}

#[cfg(unix)]
#[test]
fn filesystem_errors_use_platform_errno_names_for_loops_long_names_and_empty_pipes() {
    let directory = tempfile::tempdir().unwrap();
    let loop_path = directory.path().join("loop");
    std::os::unix::fs::symlink("loop", &loop_path).unwrap();
    let fifo = directory.path().join("pipe");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let source = format!(
        r#"
const fs=require('node:fs'),path=require('node:path'),out=[];
const directory={},loopPath=path.join(directory,'loop'),longPath=path.join(directory,'x'.repeat(300));
for(const file of [loopPath,longPath])for(const operation of [()=>fs.statSync(file),()=>fs.openSync(file,'r'),()=>fs.readFileSync(file,'utf8')]){{
 try{{operation();out.push('unexpected')}}catch(error){{out.push([error.name,error.code,error.errno,error.syscall,error.message.replaceAll(directory,'<directory>')]);}}
}}
const fd=fs.openSync(path.join(directory,'pipe'),fs.constants.O_RDWR|fs.constants.O_NONBLOCK);
try {{try{{fs.readSync(fd,Buffer.alloc(1),0,1,null)}}catch(error){{out.push([error.name,error.code,error.errno,error.syscall,error.message]);}}}}finally{{fs.closeSync(fd)}}
console.log(JSON.stringify(out));
"#,
        serde_json::to_string(&directory.path().to_string_lossy()).unwrap()
    );
    compare_node_stream_source(&source);
}

#[test]
fn native_zlib_streaming_counts_bytes_pending_close_and_iterable_pipelines_match_node() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-zlib-streaming.js"),
        &[
            "--no-warnings",
            "--expose-internals",
            "--experimental-stream-iter",
        ],
    );
}
