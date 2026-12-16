//! Unit tests of the incremental parser: framing, early failures, leniency and upgrades.

use super::*;

const LIMIT: usize = 16 * 1024;

fn events(parser: &mut Parser, outcome: HeadOutcome) -> Result<Vec<Event>, ParseError> {
    let mut events = Vec::new();
    while let Some(event) = parser.next()? {
        if matches!(event, Event::Head(_)) {
            parser.resolve_head(outcome);
        }
        events.push(event);
        if parser.at_message_start() && matches!(events.last(), Some(Event::Head(_))) {
            events.push(Event::Complete(Vec::new()));
        }
    }
    Ok(events)
}

#[test]
fn request_with_fixed_body_arrives_in_pieces() {
    let mut parser = Parser::new(Kind::Request, LIMIT, false);
    parser.push(b"POST /a HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nhe");
    let first = events(&mut parser, HeadOutcome::Body).unwrap();
    assert!(
        matches!(&first[0], Event::Head(head) if head.method == "POST" && head.url == "/a" && head.keep_alive)
    );
    assert!(matches!(&first[1], Event::Body(body) if body == b"he"));
    parser.push(b"llo");
    let second = events(&mut parser, HeadOutcome::Body).unwrap();
    assert!(matches!(&second[0], Event::Body(body) if body == b"llo"));
    assert!(parser.at_message_start());
}

#[test]
fn chunked_response_with_trailers() {
    let mut parser = Parser::new(Kind::Response, LIMIT, false);
    parser.push(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nX-T: 1\r\n\r\n",
    );
    let events = events(&mut parser, HeadOutcome::Body).unwrap();
    assert!(matches!(&events[1], Event::Body(body) if body == b"abc"));
    assert!(matches!(&events[2], Event::Complete(trailers) if trailers[0].0 == "X-T"));
}

#[test]
fn unknown_method_fails_early() {
    let mut parser = Parser::new(Kind::Request, LIMIT, false);
    parser.push(b"GARBAGE\r\n\r\n");
    let error = parser.next().err().unwrap();
    assert_eq!((error.code, error.bytes_parsed), ("HPE_INVALID_METHOD", 1));
}

#[test]
fn length_with_transfer_encoding_fails() {
    let mut parser = Parser::new(Kind::Request, LIMIT, false);
    parser.push(b"GET / HTTP/1.1\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n");
    assert_eq!(
        parser.next().err().unwrap().code,
        "HPE_INVALID_TRANSFER_ENCODING"
    );
}

#[test]
fn unchunked_request_transfer_encoding_fails_after_its_head() {
    let mut parser = Parser::new(Kind::Request, LIMIT, false);
    parser.push(b"POST / HTTP/1.1\r\nTransfer-Encoding: chunkedchunked\r\n\r\n1\r\nA\r\n");
    assert!(matches!(parser.next(), Ok(Some(Event::Head(_)))));
    parser.resolve_head(HeadOutcome::Body);
    assert_eq!(
        parser.next().err().unwrap().code,
        "HPE_INVALID_TRANSFER_ENCODING"
    );
}

#[test]
fn leading_empty_lines_precede_a_response() {
    let mut parser = Parser::new(Kind::Response, LIMIT, false);
    parser.push(b"\r\n\r\nHTTP/1.1 204 No Content\r\n\r\n");
    assert!(matches!(parser.next(), Ok(Some(Event::Head(_)))));
}

#[test]
fn lenient_parser_accepts_control_bytes_in_values() {
    let head = b"HTTP/1.1 200 OK\r\nHello: foo\x08foo\r\nContent-Length: 0\r\n\r\n";
    for lenient in [false, true] {
        let mut parser = Parser::new(Kind::Response, LIMIT, lenient);
        parser.push(head);
        assert_eq!(parser.next().is_ok(), lenient);
    }
}

#[test]
fn response_without_length_reads_until_eof() {
    let mut parser = Parser::new(Kind::Response, LIMIT, false);
    parser.push(b"HTTP/1.0 200 OK\r\n\r\nbody");
    let events = events(&mut parser, HeadOutcome::Body).unwrap();
    assert!(matches!(&events[0], Event::Head(head) if !head.keep_alive));
    assert!(matches!(parser.finish().unwrap(), Some(Event::Complete(_))));
}

#[test]
fn upgrade_keeps_the_bytes_after_the_head() {
    let mut parser = Parser::new(Kind::Request, LIMIT, false);
    parser.push(b"GET / HTTP/1.1\r\nConnection: Upgrade\r\nUpgrade: ws\r\n\r\nrest");
    let Ok(Some(Event::Head(head))) = parser.next() else {
        panic!("head")
    };
    assert!(head.upgrade);
    parser.resolve_head(HeadOutcome::Upgrade);
    assert_eq!(parser.take_remaining(), b"rest");
}

#[test]
fn oversized_head_overflows() {
    let mut parser = Parser::new(Kind::Request, 32, false);
    parser.push(b"GET / HTTP/1.1\r\nX: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    assert_eq!(parser.next().err().unwrap().code, "HPE_HEADER_OVERFLOW");
}
