//! Node child-process conformance tests: tcp sockets.

use super::*;

#[cfg(unix)]
#[test]
fn tcp_peer_reset_preserves_os_errno_syscall_and_error_message() {
    use std::io::Read;
    use std::net::TcpListener;
    use std::os::fd::AsRawFd;
    use std::time::Instant;
    let mut observations = Vec::new();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let (mut socket, _) = loop {
                match listener.accept() {
                    Ok(connection) => break connection,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(error) => panic!("peer accept: {error}"),
                }
            };
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            socket.read_exact(&mut [0u8; 1]).unwrap();
            let linger = libc::linger {
                l_onoff: 1,
                l_linger: 0,
            };
            // The live socket and linger value remain valid for this syscall.
            let status = unsafe {
                libc::setsockopt(
                    socket.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_LINGER,
                    std::ptr::from_ref(&linger).cast(),
                    std::mem::size_of_val(&linger) as libc::socklen_t,
                )
            };
            assert_eq!(status, 0, "{}", std::io::Error::last_os_error());
            drop(socket);
        });
        let source = format!(
            r#"
const socket=require('net').createConnection({{host:'127.0.0.1',port:{port}}});const result=[];
socket.on('connect',()=>{{result.push('connect');socket.write('x')}});
socket.on('error',error=>result.push([error.name,error.message,error.code,error.errno,error.syscall]));
socket.on('close',hadError=>{{result.push(['close',hadError]);console.log(JSON.stringify(result))}});
"#
        );
        let mut command = Command::new(executable);
        command.args(["-e", &source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        observations.push(
            quench_node_test::case_process::observe_command(command, Duration::from_secs(5))
                .unwrap(),
        );
        peer.join().unwrap();
    }
    for observation in &observations {
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
        assert!(!observation.stdout.is_empty());
    }
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}

#[cfg(unix)]
#[test]
fn local_socket_path_overloads_and_os_connection_errors_are_observable() {
    const SOURCE: &str = r#"
const net=require('net'),assert=require('assert'),fs=require('fs');const path='/tmp/quench-local-errors-'+process.pid+'.sock';
const missing=net.connect(path);missing.on('error',error=>{assert.strictEqual(error.code,'ENOENT');assert.strictEqual(error.errno,-2);assert.strictEqual(error.syscall,'connect');assert.strictEqual(error.address,path);});missing.on('close',()=>{
 const server=net.createServer(socket=>socket.end('ok'));server.listen({path},()=>{assert.strictEqual(server.address(),path);const socket=net.connect({path},()=>{assert.strictEqual(socket.connecting,false)});let output='';socket.setEncoding('utf8');socket.on('data',data=>output+=data);socket.on('end',()=>{assert.strictEqual(output,'ok');socket.end()});socket.on('close',()=>server.close(()=>{assert.strictEqual(fs.existsSync(path),false);console.log('local overload and actual ENOENT')}));});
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

#[cfg(unix)]
#[test]
fn local_socket_bind_errors_are_async_and_long_paths_preserve_os_errno() {
    const SOURCE: &str = r#"
const net=require('net'),assert=require('assert');const path='/tmp/quench-local-boundary-'+process.pid+'.sock';
const first=net.createServer();first.listen(path,()=>{
 const second=net.createServer();let returned=false;second.on('error',error=>{assert.strictEqual(returned,true);assert.strictEqual(error.code,'EADDRINUSE');assert.strictEqual(error.syscall,'listen');assert.strictEqual(error.address,path);assert.strictEqual(error.port,-1);first.close(()=>{
  const long='/tmp/'+ 'x'.repeat(10000);const server=net.createServer();server.on('error',error=>{assert.strictEqual(error.code,'EINVAL');net.connect(long).on('error',error=>{assert.strictEqual(error.code,'EINVAL');console.log('actual bind conflict and path boundary')})});server.listen(long);
 });});second.listen(path);returned=true;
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
fn tcp_connect_failures_preserve_os_fields_property_order_and_intrinsic_error() {
    const SOURCE: &str = r#"
const net=require('net'),assert=require('assert'),OriginalError=Error;
const port=Number(process.argv[1]),host=process.argv[2],result=[];
globalThis.Error=function(){throw new OriginalError('poisoned Error constructor')};
const socket=net.connect({host,port,autoSelectFamily:false});
socket.on('connect',()=>{throw new OriginalError('unexpected connection')});
socket.on('error',error=>{
 assert(error instanceof OriginalError);assert.strictEqual(error.code,'ECONNREFUSED');assert.strictEqual(error.address,host);assert.strictEqual(error.port,port);assert.strictEqual(error.syscall,'connect');
 console.log(JSON.stringify([error.name,error.code,error.errno,error.syscall,error.address,error.port,error.message,error.toString(),Object.keys(error),Object.getPrototypeOf(error).constructor===OriginalError]));
});
"#;
    for host in ["127.0.0.1", "::1"] {
        let listener = match std::net::TcpListener::bind((host, 0)) {
            Ok(listener) => listener,
            Err(_) if host == "::1" => continue,
            Err(error) => panic!("cannot reserve oracle port: {error}"),
        };
        let port = listener.local_addr().unwrap().port().to_string();
        drop(listener);
        let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
            let mut command = Command::new(executable);
            command.args(["-e", SOURCE, &port, host]);
            if executable != "node" {
                command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
            }
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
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
fn native_tcp_accept_preserves_handle_identity_and_real_close_completion() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-tcp-accept.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_tcp_close_callbacks_follow_real_libuv_lifo_requests() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-tcp-close-order.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
