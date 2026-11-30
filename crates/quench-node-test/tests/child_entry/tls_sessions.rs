//! Node child-process conformance tests: tls sessions.

use super::*;

#[test]
fn native_tls_client_exchanges_encrypted_bytes_with_independent_node_peer() {
    struct Peer(std::process::Child);
    impl Drop for Peer {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let fixtures = format!("{}/../../tests/node", env!("CARGO_MANIFEST_DIR"));
    let mut peer=Peer(Command::new("node").args(["-e",r#"
const tls=require('tls'),fs=require('fs'),path=require('path');const root=process.env.QUENCH_TLS_PEER_ROOT;
const server=tls.createServer({key:fs.readFileSync(path.join(root,'test/fixtures/keys/agent1-key.pem')),cert:fs.readFileSync(path.join(root,'test/fixtures/keys/agent1-cert.pem'))},socket=>{socket.on('error',()=>{});socket.on('data',chunk=>socket.write(chunk));socket.on('end',()=>socket.end());});
server.on('tlsClientError',()=>{});server.listen(0,'127.0.0.1',()=>console.log(server.address().port));setTimeout(()=>process.exit(0),30000);
"#]).env("QUENCH_TLS_PEER_ROOT",&fixtures).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap());
    let (_, line) = tls_peer_first_line(&mut peer.0);
    let port: u16 = line
        .trim()
        .parse()
        .expect("independent TLS peer did not start");
    let source = format!(
        r#"
const tls=require('tls'),net=require('net');const socket=tls.connect({{port:{port},host:'127.0.0.1',rejectUnauthorized:false}});let result=[];
socket.once('secureConnect',()=>{{console.log(JSON.stringify([socket instanceof tls.TLSSocket,socket instanceof net.Socket,socket.encrypted,socket.secureConnecting,socket.authorized,socket.authorizationError,socket.getProtocol()]));socket.end(Buffer.from([0,1,2,127,128,255,10,13]));}});
socket.on('data',chunk=>result.push(chunk));socket.on('end',()=>console.log(JSON.stringify(Array.from(Buffer.concat(result)))));
socket.on('error',error=>{{console.log(JSON.stringify(['error',error.name,error.code,error.message]));process.exitCode=1}});
"#
    );
    let trusted = format!(
        r#"
const tls=require('tls'),fs=require('fs');const ca=fs.readFileSync(process.env.QUENCH_TLS_PEER_ROOT+'/test/fixtures/keys/ca1-cert.pem');
const socket=tls.connect({{port:{port},host:'127.0.0.1',servername:'agent1',ca}});let text='';
socket.on('secureConnect',()=>{{const cert=socket.getPeerCertificate();console.log(JSON.stringify([socket.authorized,socket.authorizationError,cert.subject.CN,cert.issuer.CN,Buffer.isBuffer(cert.raw),cert.bits,cert.exponent]));socket.end('trusted-peer');}});
socket.on('data',chunk=>text+=chunk);socket.on('end',()=>console.log(text));socket.on('error',e=>{{console.log(JSON.stringify([e.name,e.code,e.message]));process.exitCode=1}});
"#
    );
    let rejected = format!(
        r#"
const tls=require('tls');const socket=tls.connect({{port:{port},host:'127.0.0.1'}});
socket.on('secureConnect',()=>{{console.log('unexpected secure');socket.end()}});socket.on('error',e=>console.log(JSON.stringify([e.name,e.code,e.message])));socket.on('close',()=>console.log('closed'));
"#
    );
    let mismatch = format!(
        r#"
const tls=require('tls'),fs=require('fs');const socket=tls.connect({{port:{port},host:'127.0.0.1',servername:'wrong.invalid',ca:fs.readFileSync(process.env.QUENCH_TLS_PEER_ROOT+'/test/fixtures/keys/ca1-cert.pem')}});
socket.on('secureConnect',()=>{{console.log('unexpected secure');socket.end()}});socket.on('error',e=>console.log(JSON.stringify([e.name,e.code,e.message,e.reason,e.host,e.cert?.subject.CN])));socket.on('close',()=>console.log('closed'));
"#
    );
    let direct = format!(
        r#"
const tls=require('tls'),net=require('net');const socket=new tls.TLSSocket(undefined,{{rejectUnauthorized:true,checkServerIdentity:()=>{{throw new Error('direct socket must not authorize')}}}});let result=[];
console.log(JSON.stringify([socket.getProtocol(),socket.getPeerCertificate(),socket.isSessionReused()]));
socket.once('secure',()=>{{console.log(JSON.stringify([socket instanceof tls.TLSSocket,socket instanceof net.Socket,socket.encrypted,socket.secureConnecting,socket.authorized,socket.authorizationError,socket.getProtocol()]));socket.end(Buffer.from([0,1,2,127,128,255,10,13]));}});
socket.on('secureConnect',()=>{{throw new Error('direct socket must emit secure')}});socket.on('data',chunk=>result.push(chunk));socket.on('end',()=>console.log(JSON.stringify(Array.from(Buffer.concat(result)))));
socket.on('error',error=>{{console.log(JSON.stringify(['error',error.name,error.code,error.message]));process.exitCode=1}});socket.connect({{port:{port},host:'127.0.0.1'}});socket._start();
"#
    );
    let direct_write = direct
        .replace("socket.end(Buffer.from([0,1,2,127,128,255,10,13]));", "")
        .replace("let result=[];", "let result=[];const initialHandle=socket.ssl;")
        .replace("socket.once('secure',()=>{", "socket.once('secure',()=>{console.log(JSON.stringify([socket.ssl===initialHandle,socket.ssl===socket._handle,socket.ssl.verifyError()?.code]));")
        .replace("socket.connect(", "socket.on('connect',()=>socket.end(Buffer.from([0,1,2,127,128,255,10,13])));socket.connect(")
        .replace("socket._start();", "");
    for source in [source, trusted, rejected, mismatch, direct, direct_write] {
        let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
            let mut command = Command::new(executable);
            command
                .args(["-e", &source])
                .env("QUENCH_TLS_PEER_ROOT", &fixtures);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            quench_node_test::case_process::observe_command(command, Duration::from_secs(10))
                .unwrap()
        });
        assert!(!observations[0].timed_out, "Node TLS oracle timed out");
        assert!(
            !observations[1].timed_out,
            "native TLS client timed out: {}",
            String::from_utf8_lossy(&observations[1].stderr)
        );
        assert_eq!(
            observations[0].exit_code,
            Some(0),
            "Node TLS oracle: {}",
            String::from_utf8_lossy(&observations[0].stderr)
        );
        assert_eq!(
            observations[1].exit_code,
            Some(0),
            "native TLS client: {} stdout: {} case: {source}",
            String::from_utf8_lossy(&observations[1].stderr),
            String::from_utf8_lossy(&observations[1].stdout)
        );
        assert_eq!(
            String::from_utf8_lossy(&observations[1].stdout),
            String::from_utf8_lossy(&observations[0].stdout),
            "case: {source}"
        );
    }
}

#[test]
fn native_tls_server_accepts_encrypted_bytes_from_independent_node_client() {
    use std::io::Read;
    struct Peer(std::process::Child);
    impl Drop for Peer {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let fixtures = format!("{}/../../tests/node", env!("CARGO_MANIFEST_DIR"));
    let server_source = r#"
const tls=require('tls'),net=require('net'),fs=require('fs'),path=require('path');const root=process.env.QUENCH_TLS_PEER_ROOT;
const server=tls.createServer({key:fs.readFileSync(path.join(root,'test/fixtures/keys/agent1-key.pem')),cert:fs.readFileSync(path.join(root,'test/fixtures/keys/agent1-cert.pem'))},socket=>{console.log(JSON.stringify([socket instanceof tls.TLSSocket,socket instanceof net.Socket,socket.encrypted,socket.secureConnecting,socket.getProtocol()]));socket.on('data',chunk=>socket.end(chunk));socket.on('close',()=>server.close());socket.on('error',()=>{});});
server.listen(0,'127.0.0.1',()=>console.log(server.address().port));
"#;
    let direct_server_source = r#"
const tls=require('tls'),net=require('net'),fs=require('fs'),path=require('path');const root=process.env.QUENCH_TLS_PEER_ROOT;
const context=tls.createSecureContext({key:fs.readFileSync(path.join(root,'test/fixtures/keys/agent1-key.pem')),cert:fs.readFileSync(path.join(root,'test/fixtures/keys/agent1-cert.pem'))});
const server=net.createServer(raw=>{const socket=new tls.TLSSocket(raw,{isServer:true,secureContext:context});socket.on('secure',()=>{console.log(JSON.stringify([socket instanceof tls.TLSSocket,socket instanceof net.Socket,socket.encrypted,socket.secureConnecting,socket.getProtocol()]));socket.on('data',chunk=>socket.end(chunk));socket.on('close',()=>server.close());});socket.on('error',()=>{});});
server.listen(0,'127.0.0.1',()=>console.log(server.address().port));
"#;
    let delayed_server_source = direct_server_source
        .replace("raw=>{const socket=", "raw=>{setTimeout(()=>{console.log(JSON.stringify([raw.readableLength>0,raw.bytesRead>0,raw.readableFlowing==null]));const socket=")
        .replace("socket.on('error',()=>{});});", "socket.on('error',()=>{});},100);});");
    let abrupt_server_source =
        direct_server_source.replace("chunk=>socket.end(chunk)", "chunk=>socket.destroy()");
    // Keep the abrupt-close client open until the server destroys its socket.
    // Racing both peers' shutdown can make even Node's client alternate between
    // clean EOF and ECONNRESET. Compare full outcomes on a directed exchange.
    for (server_source, half_close) in [
        (server_source, true),
        (direct_server_source, true),
        (delayed_server_source.as_str(), true),
        (abrupt_server_source.as_str(), false),
    ] {
        let observations=["node",env!("CARGO_BIN_EXE_run-parallel")].map(|executable|{
        let mut command=Command::new(executable);command.args(["-e",server_source]).env("QUENCH_TLS_PEER_ROOT",&fixtures).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        if executable!="node"{command.env(quench::shared_run::CHILD_RUNNER_ENV,"1");}
        let mut peer=Peer(command.spawn().unwrap());let (mut stdout,line)=tls_peer_first_line(&mut peer.0);
        let port:u16=line.trim().parse().expect("TLS server did not start");
        let send=if half_close {"end"} else {"write"};
        let source=format!(r#"
const tls=require('tls'),fs=require('fs');const socket=tls.connect({{port:{port},host:'127.0.0.1',servername:'agent1',ca:fs.readFileSync(process.env.QUENCH_TLS_PEER_ROOT+'/test/fixtures/keys/ca1-cert.pem')}});let chunks=[];
socket.on('secureConnect',()=>socket.{send}(Buffer.from([0,22,23,127,254,255])));socket.on('data',chunk=>chunks.push(chunk));socket.on('end',()=>console.log(JSON.stringify([socket.authorized,Array.from(Buffer.concat(chunks))])));socket.on('error',e=>{{console.log(e.code,e.message);process.exitCode=1}});
"#);
        let mut client=Command::new("node");client.args(["-e",&source]).env("QUENCH_TLS_PEER_ROOT",&fixtures);
        let result=quench_node_test::case_process::observe_command(client,Duration::from_secs(10)).unwrap();
        assert!(!result.timed_out,"external client timed out");assert_eq!(result.signal,None,"external client crashed");
        assert_eq!(result.exit_code,Some(0),"engine {executable}; server {server_source}; client stdout: {}; stderr: {}",String::from_utf8_lossy(&result.stdout),String::from_utf8_lossy(&result.stderr));
        let deadline=std::time::Instant::now()+Duration::from_secs(5);
        let status=loop{
            if let Some(status)=peer.0.try_wait().unwrap(){break status;}
            if std::time::Instant::now()>=deadline{let _=peer.0.kill();let _=peer.0.wait();panic!("TLS server did not close after peer EOF");}
            std::thread::sleep(Duration::from_millis(10));
        };
        let mut rest=String::new();stdout.read_to_string(&mut rest).unwrap();
        assert!(status.success(),"TLS server failed");
        (result.exit_code,result.signal,result.stdout,result.stderr,rest)
    });
        assert_eq!(observations[1], observations[0]);
    }
}

#[test]
fn tls_wrapped_parent_and_tls_handle_share_original_reading_view() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/node/test/fixtures/keys/");
    let source = r#"
'use strict';
const net=require('net'),tls=require('tls'),fs=require('fs');const output=[];
const root=__FIXTURE_KEYS__;
const server=tls.createServer({key:fs.readFileSync(root+'agent1-key.pem'),cert:fs.readFileSync(root+'agent1-cert.pem')}).listen(0,()=>{
 const plain=net.connect(server.address().port,()=>{
  const secure=tls.connect({socket:plain,rejectUnauthorized:false},()=>{
   const parent=plain._handle,handle=secure._handle,descriptor=Object.getOwnPropertyDescriptor(parent,'reading');
   output.push([typeof descriptor.get,typeof descriptor.set,parent.reading===handle.reading]);
   handle.reading=false;output.push(parent.reading);parent.reading=true;output.push(handle.reading);
   secure.destroy();server.close(()=>console.log(JSON.stringify(output)));
  });
 });
});
"#.replace("__FIXTURE_KEYS__", &serde_json::to_string(&format!("{}/", fixtures.display())).unwrap());
    compare_node_stream_source(&source);
}
