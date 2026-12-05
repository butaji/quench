//! Protocol tests: a request and its response exchanged between a client and a server, and a
//! connection that refuses a bad preface.

use super::*;

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        sensitive: false,
    }
}

/// Carry each side's output to the other until both are quiet.
fn exchange(client: &mut Connection, server: &mut Connection) -> (Vec<Event>, Vec<Event>) {
    let (mut client_events, mut server_events) = (Vec::new(), Vec::new());
    loop {
        let to_server = client.take_output();
        let to_client = server.take_output();
        if to_server.is_empty() && to_client.is_empty() {
            break;
        }
        server.receive(&to_server);
        client.receive(&to_client);
        client_events.extend(client.take_events());
        server_events.extend(server.take_events());
    }
    (client_events, server_events)
}

/// The request body arrived whole, and its end surfaced.
fn assert_request_received(server_events: &[Event]) {
    let received: usize = server_events
        .iter()
        .map(|event| {
            if let Event::Data { bytes, .. } = event {
                bytes.len()
            } else {
                0
            }
        })
        .sum();
    assert_eq!(received, 100_000);
    assert!(
        server_events
            .iter()
            .any(|event| matches!(event, Event::Data { end: true, .. }))
    );
}

/// The response surfaced on the client, and both sides closed the stream.
fn assert_response_closed(client_events: &[Event], server_events: &[Event]) {
    assert!(client_events.iter().any(|event| matches!(
        event,
        Event::Headers {
            category: Category::Response,
            ..
        }
    )));
    assert!(
        client_events
            .iter()
            .any(|event| matches!(event, Event::StreamClosed { code: 0, .. }))
    );
    assert!(
        server_events
            .iter()
            .any(|event| matches!(event, Event::StreamClosed { code: 0, .. }))
    );
}

#[test]
fn request_and_response_close_the_stream() {
    let mut client = Connection::new(Role::Client);
    let mut server = Connection::new(Role::Server);
    client.submit_settings(Vec::new()).unwrap();
    server.submit_settings(Vec::new()).unwrap();
    let id = client
        .submit_request(
            &[field(":method", "POST"), field(":path", "/")],
            false,
            false,
        )
        .unwrap();
    client.write(id, vec![1; 100_000]);
    client.shutdown(id);
    let (_, server_events) = exchange(&mut client, &mut server);
    assert_request_received(&server_events);
    server
        .submit_headers(id, &[field(":status", "200")], false)
        .unwrap();
    server.write(id, b"hello".to_vec());
    server.shutdown(id);
    let (client_events, server_events) = exchange(&mut client, &mut server);
    assert_response_closed(&client_events, &server_events);
}

#[test]
fn rejects_a_bad_preface() {
    let mut server = Connection::new(Role::Server);
    server.receive(b"GET / HTTP/1.1\r\n");
    assert!(matches!(
        server.take_events()[..],
        [Event::ConnectionError { .. }]
    ));
}
