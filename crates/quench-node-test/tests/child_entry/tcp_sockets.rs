//! Node child-process conformance tests: tcp sockets.

use super::*;

#[cfg(unix)]
fn peer_reset_source(port: u16) -> String {
    format!(
        r#"
const socket=require('net').createConnection({{host:'127.0.0.1',port:{port}}});const result=[];
socket.on('connect',()=>{{result.push('connect');socket.write('x')}});
socket.on('error',error=>result.push([error.name,error.message,error.code,error.errno,error.syscall]));
socket.on('close',hadError=>{{result.push(['close',hadError]);console.log(JSON.stringify(result))}});
"#
    )
}

/// Accepts one connection, waits for the guest's first byte, then resets it with `SO_LINGER`.
fn spawn_linger_reset_peer(listener: std::net::TcpListener) -> std::thread::JoinHandle<()> {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let (mut socket, _) = loop {
            match listener.accept() {
                Ok(connection) => break connection,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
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
    })
}

#[cfg(unix)]
#[test]
fn tcp_peer_reset_preserves_os_errno_syscall_and_error_message() {
    use std::net::TcpListener;
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = spawn_linger_reset_peer(listener);
        let source = peer_reset_source(port);
        let mut command = runner_command(executable);
        command.args(["-e", &source]);
        let observation =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(5))
                .unwrap();
        peer.join().unwrap();
        observation
    });
    assert_node_pair_matches(&observations, |observation| {
        assert_clean_run(observation);
        assert!(!observation.stdout.is_empty());
    });
    assert_eq!(observations[0].stdout, observations[1].stdout);
}

#[cfg(unix)]
regression!(local_socket_path_overloads_and_os_connection_errors_are_observable);

#[cfg(unix)]
regression!(local_socket_bind_errors_are_async_and_long_paths_preserve_os_errno);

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
        compare_node_command(
            |command| {
                command.args(["-e", SOURCE, &port, host]);
            },
            Duration::from_secs(15),
        );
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
