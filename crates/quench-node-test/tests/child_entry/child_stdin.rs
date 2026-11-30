//! Node child-process conformance tests: child stdin.

use super::*;

#[test]
#[cfg(unix)]
fn stdin_reads_pipe_bytes_and_releases_input_at_end() {
    let source = r#"const pieces=[];let buffers=true;const stream=process.stdin;
console.log('identity',stream===process.stdin,stream.fd,stream.readable,typeof stream.resume,typeof stream.pause);
stream.on('data',chunk=>{buffers&&=Buffer.isBuffer(chunk);pieces.push(chunk)});
stream.on('end',()=>console.log('input',buffers,Buffer.concat(pieces).toString('utf8')));"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        let (reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
        std::io::Write::write_all(&mut writer, "hello 😀\nworld".as_bytes()).unwrap();
        drop(writer);
        let input: std::os::fd::OwnedFd = reader.into();
        command.stdin(std::process::Stdio::from(input));
        quench_node_test::case_process::observe_command(command, Duration::from_secs(10)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(observation.exit_code, Some(0));
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[test]
#[cfg(unix)]
fn cli_stdin_preserves_source_arguments_and_commonjs_origin() {
    let source = "console.log(JSON.stringify([process.argv.slice(1),process.execArgv,__filename,__dirname,module.id,require('path').basename(module.filename)]));";
    for arguments in [vec![], vec!["-", "--argument"]] {
        let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
            let mut command = Command::new(executable);
            command.args(&arguments);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            let (reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
            std::io::Write::write_all(&mut writer, source.as_bytes()).unwrap();
            drop(writer);
            let input: std::os::fd::OwnedFd = reader.into();
            command.stdin(std::process::Stdio::from(input));
            quench_node_test::case_process::observe_command(command, Duration::from_secs(10))
                .unwrap()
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
}

#[test]
#[cfg(unix)]
fn open_stdin_repeats_public_getter_and_preserves_resume_receiver() {
    let source = r#"const trace=[];const second={};const first={resume(){trace.push(this===first)}};let reads=0;
Object.defineProperty(process,'stdin',{configurable:true,get(){trace.push('get');return ++reads===1?first:second}});
console.log(JSON.stringify([process.openStdin.call(null)===second,process.openStdin.name,process.openStdin.length,trace]));"#;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = Command::new(executable);
        command.args(["-e", source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        quench_node_test::case_process::observe_command(command, Duration::from_secs(10)).unwrap()
    });
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(observation.exit_code, Some(0));
        assert!(observation.stderr.is_empty());
    }
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[test]
fn child_stdin_backpressure_preserves_bytes_and_finishes_synchronously_drained_tail() {
    const SOURCE: &str = r#"
const assert=require('assert');
const child=require('child_process').spawn(process.execPath,['-e',`let n=0;process.stdin.on('data',b=>n+=b.length);process.stdin.on('end',()=>console.log(n));`]);
let output='', callbacks=0, finished=false;
child.stdout.on('data',chunk=>output+=chunk);
assert.strictEqual(child.stdin.write(Buffer.alloc(1024*1024),()=>callbacks++),false);
assert(child.stdin.writableLength>0);
for(let i=0;i<10;i++)child.stdin.write(Buffer.alloc(1),()=>callbacks++);
child.stdin.end(()=>finished=true);
child.on('close',(code)=>{assert.strictEqual(code,0);assert.strictEqual(callbacks,11);assert(finished);assert.strictEqual(output,'1048586\n');console.log('complete');});
"#;
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = Command::new(executable);
        command.args(["-e", SOURCE]);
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

#[test]
fn descriptor_read_write_forwarding_does_not_invoke_public_argument_iterators() {
    compare_node_stream_source(
        r#"
const fs=require('node:fs'),os=require('node:os'),path=require('node:path');const directory=fs.mkdtempSync(path.join(os.tmpdir(),'quench-fs-iterator-')),file=path.join(directory,'file');fs.writeFileSync(file,'---');
const fd=fs.openSync(file,'r+'),source=Buffer.from('Q'),target=Buffer.alloc(1),prototype=Object.getPrototypeOf([][Symbol.iterator]()),descriptor=Object.getOwnPropertyDescriptor(prototype,'next'),marker={},out=[],poison=function(){throw marker};
try {
 Object.defineProperty(prototype,'next',{...descriptor,value:poison});
 try{out[0]=fs.writeSync(fd,source,0,1,0)}catch(error){out[0]=error===marker?'iterator-marker':error.message}
 out[3]=prototype.next===poison;
 try{out[1]=fs.readSync(fd,target,0,1,0)}catch(error){out[1]=error===marker?'iterator-marker':error.message}
 out[4]=prototype.next===poison;
}finally{Object.defineProperty(prototype,'next',descriptor);fs.closeSync(fd);fs.rmSync(directory,{recursive:true,force:true})}
out[2]=target[0];console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn child_stdin_destruction_closes_pipe_and_precedes_exit_observers() {
    let observations = compare_node_stream_source(
        r#"
const assert=require('assert'),{spawn}=require('child_process');
const child=spawn(process.execPath,['-e',`process.stdin.resume();process.stdin.on('end',()=>process.exit(0));`]);
const original=child.stdin.destroy;let calls=0,exited=false;
child.stdin.destroy=function(...args){calls++;return Reflect.apply(original,this,args)};
child.on('error',error=>{throw error});
child.on('spawn',()=>child.stdin.destroy());
child.on('exit',(code,signal)=>{assert.strictEqual(code,0);assert.strictEqual(signal,null);assert(child.stdin.destroyed);assert(calls>=2);assert.strictEqual(child._handle,null);exited=true});
child.on('close',()=>{assert(exited);console.log(JSON.stringify({complete:true}))});
"#,
    );
    assert_eq!(
        String::from_utf8_lossy(&observations[1].stdout).trim(),
        r#"{"complete":true}"#
    );
}
