//! Tests of the event loop's active handle and network resource queries.

use crate::host::node_host::{NetServer, NetServerPhase, NetSocket, NodeHost};
use crate::modules::net_shared_vm::{
    native_tcp_bind, native_tcp_close, native_tcp_create, native_tcp_listen,
};
use quench_runtime::{Engine, RootId, Runtime, Value};
use std::net::{Ipv4Addr, SocketAddr};

const TEST_BACKLOG: i32 = 1;
const TEST_TCP_FLAGS: u32 = 0;
const EXPECTED_HANDLE_COUNT: f64 = 2.0;

fn seed_active_network_state(runtime: &mut Runtime<NodeHost>) {
    let socket_root = runtime.string_rooted("socket");
    let server_root = runtime.string_rooted("server");
    let closing_root = runtime.string_rooted("closing");
    let shared = runtime.host_mut().shared_state();
    let mut state = shared.borrow_mut();
    let _ = &mut *state.modules.tls_contexts;
    let socket_id = native_tcp_create(&mut state.tcp).unwrap();
    let server_id = native_tcp_create(&mut state.tcp).unwrap();
    let loopback = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    native_tcp_bind(&mut state.tcp, server_id, loopback, TEST_TCP_FLAGS).unwrap();
    native_tcp_listen(&mut state.tcp, server_id, TEST_BACKLOG).unwrap();
    let closing_id = native_tcp_create(&mut state.tcp).unwrap();
    native_tcp_close(&mut state.tcp, closing_id);
    state.net.sockets.insert(
        socket_id,
        NetSocket {
            root: socket_root,
            encoding: None,
            parent_server: None,
            write_callbacks: Default::default(),
        },
    );
    state.net.servers.insert(
        server_id,
        NetServer {
            root: server_root,
            listener: server_id,
            connections: Default::default(),
            phase: NetServerPhase::Listening,
        },
    );
    state.net.closing_sockets.insert(closing_id, closing_root);
}

fn assert_string_at(runtime: &mut Runtime<NodeHost>, array: RootId, index: &str, text: &str) {
    let value = runtime.get_named_property_rooted(array, index).unwrap();
    assert_eq!(
        runtime.string_text_rooted(value).unwrap().as_deref(),
        Some(text)
    );
}

#[test]
fn active_handle_and_network_queries_release_state_borrow_before_gc() {
    let mut runtime = Runtime::new(NodeHost::new(vec!["quench".into()]));
    let program = Engine::specialize("0;", "event-loop-active-handles.js").unwrap();
    runtime.execute(&program).unwrap();
    seed_active_network_state(&mut runtime);

    let shared = runtime.host_mut().shared_state();
    let undefined = runtime.root(Value::UNDEFINED);
    let get_handles = runtime
        .host_function(crate::host::shared_vm::operation!(
            "processGetActiveHandles"
        ))
        .unwrap();
    let handles = runtime.call_rooted(get_handles, undefined, &[]).unwrap();
    assert!(shared.try_borrow_mut().is_ok());
    let length = runtime
        .get_named_property_rooted(handles, "length")
        .unwrap();
    assert_eq!(
        runtime.rooted_value(length).unwrap().as_number(),
        Some(EXPECTED_HANDLE_COUNT)
    );

    let get_resources = runtime
        .host_function(crate::host::shared_vm::operation!(
            "processGetActiveResourcesInfo"
        ))
        .unwrap();
    let resources = runtime.call_rooted(get_resources, undefined, &[]).unwrap();
    assert!(shared.try_borrow_mut().is_ok());
    assert_string_at(&mut runtime, resources, "0", "TCPSocketWrap");
    assert_string_at(&mut runtime, resources, "1", "TCPServerWrap");
    runtime.collect(&program).unwrap();
}
