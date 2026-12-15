//! Node child-process conformance tests: child spawn options.

use super::*;

#[test]
#[cfg(unix)]
fn filesystem_descriptors_match_node_positioned_io_and_spawn_inheritance() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("descriptor.txt");
    let source = r#"const fs=require('fs'),{spawn}=require('child_process');const path=process.argv[1];
fs.writeFileSync(path,'abcdef');const fd=fs.openSync(path,'r+');const bytes=Buffer.alloc(6,45);
const read=fs.readSync(fd,bytes,2,3,1);const written=fs.writeSync(fd,Buffer.from('XY'),1,1,3);
console.log(JSON.stringify([read,bytes.toString(),written,fs.readFileSync(path,'utf8'),fs.fstatSync(fd).isFile()]));
fs.writeSync(1,'descriptor-stdout\n');const child=spawn(process.execPath,['-e',`const fs=require('fs'),buffer=Buffer.alloc(3);const n=fs.readSync(0,buffer,0,buffer.length,null);console.log(JSON.stringify([n,buffer.toString()]));`],{stdio:[fd,'pipe','ignore']});
let output='';child.stdout.on('data',chunk=>output+=chunk);child.on('error',error=>{throw error});child.on('close',(code,signal)=>{fs.closeSync(fd);console.log(JSON.stringify([child.stdin===null,code,signal,output]));});"#;
    compare_node_command(
        |command| {
            command.args(["-e", source, path.to_str().unwrap()]);
        },
        Duration::from_secs(10),
    );
}

const CHILD_ENVIRONMENT_COERCION_INHERITANCE_AND_UNDEFINED_MATCH_NODE_SOURCE: &str = r#"
const {spawn,spawnSync}=require('child_process');const trace=[];
const env=Object.create({INHERITED:9,MASKED:'prototype'});
Object.defineProperty(env,'MASKED',{value:'hidden',enumerable:false});
Object.assign(env,{NUMBER:42,BOOL:false,NULL:null,UNDEFINED:undefined,EMPTY:'',
 OBJECT:{toString(){trace.push('coerce');return 'object-value'}}});
Object.defineProperty(env,'GETTER',{enumerable:true,get(){trace.push('get');return 7}});
env[Symbol('ignored')]='symbol';
const childSource="console.log(JSON.stringify(['NUMBER','BOOL','NULL','UNDEFINED','EMPTY','OBJECT','GETTER','INHERITED','MASKED'].map(key=>[key,process.env[key]??null])))";
const sync=spawnSync(process.execPath,['-e',childSource],{env});
const result=[sync.status,sync.stdout.toString().trim(),trace.slice()];
for(const value of ['x\0y',Symbol('value')]){
 try{spawnSync(process.execPath,['-e',''],{env:{VALUE:value}})}
 catch(error){result.push([error.name,error.code??null,error.message])}
}
const marker={};try{spawnSync(process.execPath,['-e',''],{env:{get VALUE(){throw marker}}})}
catch(error){result.push(error===marker)}
trace.length=0;const child=spawn(process.execPath,['-e',childSource],{env});let output='';
child.stdout.on('data',chunk=>output+=chunk);child.on('error',error=>{throw error});
child.on('close',code=>{result.push(code,output.trim(),trace.slice());console.log(JSON.stringify(result))});
"#;

#[test]
fn child_environment_coercion_inheritance_and_undefined_match_node() {
    const SOURCE: &str = CHILD_ENVIRONMENT_COERCION_INHERITANCE_AND_UNDEFINED_MATCH_NODE_SOURCE;
    assert!(!compare_node_source_within(SOURCE, &[], Duration::from_secs(5))[0].stdout.is_empty());
}

const TCP_REUSE_PORT_SHARES_OS_LISTENERS_ACROSS_PROCESSES_LIKE_NODE_SOURCE: &str = r#"
const assert=require('assert'),net=require('net'),cp=require('child_process');
const hosts=['127.0.0.1','::'];const result=[];
function next(){if(!hosts.length){console.log(JSON.stringify(result));return}
 const host=hosts.shift();const first=net.createServer();
 first.listen({host,port:0,reusePort:true},()=>{
  const port=first.address().port;const second=net.createServer();
  second.listen({host,port,reusePort:true},()=>{
   assert.strictEqual(second.address().port,port);
   const source="const net=require('net');const server=net.createServer();server.listen({host:process.env.HOST,port:+process.env.PORT,reusePort:true},()=>server.close(()=>console.log('bound')));";
   const child=cp.spawnSync(process.execPath,['-e',source],{env:{...process.env,HOST:host,PORT:port}});
   assert.strictEqual(child.status,0,child.stderr.toString());
   assert.strictEqual(child.stdout.toString(),'bound\n');
   result.push([first.address().family,second.address().family,true]);
   second.close(()=>first.close(next));
  });
 });
}next();
"#;

#[cfg(target_os = "linux")]
#[test]
fn tcp_reuse_port_shares_os_listeners_across_processes_like_node() {
    const SOURCE: &str = TCP_REUSE_PORT_SHARES_OS_LISTENERS_ACROSS_PROCESSES_LIKE_NODE_SOURCE;
    assert!(!compare_node_source_within(SOURCE, &[], Duration::from_secs(5))[0].stdout.is_empty());
}

#[test]
fn child_launches_inherit_guest_cwd_and_resolve_relative_overrides() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(directory.path().join("nested/other")).unwrap();
    std::fs::write(
        directory.path().join("child.cjs"),
        "console.log(require('path').basename(process.cwd()))",
    )
    .unwrap();
    const SOURCE: &str = r#"
const cp=require('child_process'),path=require('path'),original=process.cwd(),child=path.join(original,'child.cjs'),result=[];process.chdir('nested');
for(const [tag,options] of [['default',{}],['relative',{cwd:'other'}],['absolute',{cwd:original}]]){const r=cp.spawnSync(process.execPath,['-e',"console.log(require('path').basename(process.cwd()))"],options);result.push([tag,r.status,r.stdout.toString().trim(),!!r.error]);}
let pending=3;for(const [tag,options] of [['async-default',{}],['async-relative',{cwd:'other'}],['fork-default',{silent:true,execArgv:[]}]]){const p=tag==='fork-default'?cp.fork(child,[],options):cp.spawn(process.execPath,['-e',"console.log(require('path').basename(process.cwd()))"],options);let text='';p.stdout.on('data',chunk=>text+=chunk);p.on('close',code=>{result.push([tag,code,text.trim()]);if(--pending===0)console.log(JSON.stringify(result.sort((a,b)=>a[0].localeCompare(b[0]))));});}
"#;
    compare_node_command(
        |command| {
            command.current_dir(directory.path()).args(["-e", SOURCE]);
        },
        Duration::from_secs(10),
    );
}

const CHILDREN_INHERIT_DIRECTORY_IDENTITY_AFTER_RENAME_AND_UNLINK_SOURCE: &str = r#"
const assert=require('assert'),fs=require('fs'),path=require('path'),cp=require('child_process');
const parent=process.cwd(),preload=path.join(parent,'preload.cjs'),old=path.join(parent,'old'),renamed=path.join(parent,'renamed');
fs.mkdirSync(old);process.chdir(old);fs.renameSync(old,renamed);
assert.strictEqual(process.cwd(),renamed);
const read='console.log(process.cwd())';
let child=cp.spawnSync(process.execPath,['-e',read]);
assert.strictEqual(child.status,0);assert.strictEqual(child.stdout.toString().trim(),renamed);assert.strictEqual(child.stderr.toString(),'');
fs.rmdirSync(renamed);
assert.strictEqual(process.cwd(),renamed);
process.chdir(parent);const uncached=path.join(parent,'uncached');fs.mkdirSync(uncached);process.chdir(uncached);fs.rmdirSync(uncached);
assert.throws(()=>process.cwd(),{code:'ENOENT',syscall:'uv_cwd',errno:-2});
child=cp.spawnSync(process.execPath,['-e','0']);assert.strictEqual(child.status,0);assert.strictEqual(child.stderr.length,0);
child=cp.spawnSync(process.execPath,['-r',preload,'-e','console.log(globalThis.fromPreload)']);
assert.strictEqual(child.status,0);assert.strictEqual(child.stdout.toString(),'42\n');assert.strictEqual(child.stderr.toString(),'');
child=cp.spawnSync(process.execPath,['-e',read],{cwd:'..'});
assert.strictEqual(child.status,0);assert.strictEqual(child.stdout.toString().trim(),parent);
const asyncChild=cp.spawn(process.execPath,['-e','0']);
asyncChild.on('error',error=>{throw error});asyncChild.on('exit',(status,signal)=>{assert.strictEqual(status,0);assert.strictEqual(signal,null);console.log('directory-identity')});
"#;

#[cfg(target_os = "linux")]
#[test]
fn children_inherit_directory_identity_after_rename_and_unlink() {
    const SOURCE: &str = CHILDREN_INHERIT_DIRECTORY_IDENTITY_AFTER_RENAME_AND_UNLINK_SOURCE;
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(
            directory.path().join("preload.cjs"),
            "globalThis.fromPreload=42",
        )
        .unwrap();
        let mut command = runner_command(executable);
        command.current_dir(directory.path()).args(["-e", SOURCE]);
        let observation =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(5))
                .unwrap();
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
        assert_eq!(observation.stdout, b"directory-identity\n");
    }
}
regression!(child_cwd_accepts_file_urls_and_bytes_and_rejects_invalid_paths_before_launch);
regression!(child_options_snapshot_getters_once_and_validate_common_fields_in_native_code);

#[cfg(target_os = "linux")]
regression!(child_identity_uses_kernel_credentials_sessions_and_spawn_error_boundaries);
regression!(child_file_and_argument_null_validation_preserves_node_codes_and_messages);
regression!(child_disposal_and_sync_shell_options_observe_public_hooks_and_native_validation);

#[cfg(unix)]
regression!(child_process_reference_state_and_public_handle_hooks_match_node_liveness);
regression!(process_execve_replaces_the_process_and_reports_errors_like_node);
