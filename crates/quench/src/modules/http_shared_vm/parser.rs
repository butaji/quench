//! An incremental HTTP/1 message parser with llhttp's strict-mode rules: the request and
//! response heads, Content-Length and chunked framing, keep-alive and upgrade detection,
//! and llhttp's error codes and reasons. Bytes go in with `push`; `next` yields one event
//! at a time, so the caller can decide how a message's body is read once its head is known.

use crate::modules::http_protocol::HTTP_METHODS;

#[path = "parser/failure.rs"]
mod failure;
#[path = "parser/framing.rs"]
mod framing;
#[path = "parser/head.rs"]
mod head;
use failure::Failure;
use head::{header_lines, line_ends, parse_head};

/// Which side of an exchange the parser reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Request,
    Response,
}

/// A parsed message head, as llhttp's `on_headers_complete` reports it.
#[derive(Default)]
pub(crate) struct Head {
    pub(crate) major: u8,
    pub(crate) minor: u8,
    /// The request line's method and target (requests only).
    pub(crate) method: String,
    pub(crate) url: String,
    /// The status line's code and reason phrase (responses only).
    pub(crate) status: u16,
    pub(crate) reason: String,
    /// The header lines as `[name, value]` pairs, in wire order.
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) upgrade: bool,
    pub(crate) keep_alive: bool,
}

pub(crate) enum Event {
    Head(Head),
    Body(Vec<u8>),
    /// The message ended, with its trailer lines.
    Complete(Vec<(String, String)>),
}

/// How the caller reads the body of the head just parsed (llhttp's
/// `on_headers_complete` result).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeadOutcome {
    Body,
    SkipBody,
    Upgrade,
}

/// A parse failure: llhttp's error name and reason, and the bytes of the current input
/// consumed before it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ParseError {
    pub(crate) code: &'static str,
    pub(crate) reason: &'static str,
    pub(crate) bytes_parsed: usize,
}

const CRLF: &[u8] = b"\r\n";
const HEAD_END: &[u8] = b"\r\n\r\n";
const HTTP_PREFIX: &str = "HTTP/";
/// A status code's digit count.
pub(crate) const STATUS_DIGITS: usize = 3;
use crate::modules::http_shared_vm::outgoing::CHUNK_SIZE_RADIX;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Head,
    /// A head is out; its body mode waits for `resolve_head`.
    AwaitingOutcome(Framing),
    Fixed(usize),
    /// A body's last byte is out; the message's completion is next.
    BodyEnd,
    ChunkSize,
    ChunkData(usize),
    ChunkDataEnd,
    Trailers,
    UntilEof,
    Upgraded,
    /// The head is out, but its framing is invalid: the failure is next.
    Rejected(Failure),
    Failed,
}

/// How a message's body is delimited, from its head.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Framing {
    None,
    Fixed(usize),
    Chunked,
    UntilEof,
    /// A head llhttp delivers before failing it (`after_headers_complete`).
    Rejected(Failure),
}

pub(crate) struct Parser {
    kind: Kind,
    state: State,
    buffer: Vec<u8>,
    /// The unconsumed bytes of earlier inputs at the start of the current one.
    carried: usize,
    /// The bytes of the current input consumed so far.
    consumed: usize,
    /// The largest head, in bytes.
    max_header_size: usize,
    /// The method of the request a response answers: a `HEAD` response has no body.
    head_request: bool,
    /// When the current message's first byte arrived (server timeouts).
    pub(crate) started: Option<std::time::Instant>,
    /// `insecureHTTPParser`: header values may hold any byte.
    lenient: bool,
}

impl Parser {
    pub(crate) fn new(kind: Kind, max_header_size: usize, lenient: bool) -> Self {
        Self {
            kind,
            state: State::Head,
            buffer: Vec::new(),
            carried: 0,
            consumed: 0,
            max_header_size,
            head_request: false,
            started: None,
            lenient,
        }
    }

    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }

    pub(crate) fn set_head_request(&mut self, head_request: bool) {
        self.head_request = head_request;
    }

    pub(crate) fn push(&mut self, bytes: &[u8]) {
        self.carried = self.buffer.len();
        self.consumed = 0;
        self.buffer.extend_from_slice(bytes);
    }

    /// Whether a message has started and not yet ended.
    pub(crate) fn in_message(&self) -> bool {
        !matches!(self.state, State::Head | State::Upgraded | State::Failed)
            || !self.buffer.is_empty()
    }

    /// Whether the current message's head is still being read.
    pub(crate) fn in_head(&self) -> bool {
        self.state == State::Head && !self.buffer.is_empty()
    }

    /// The bytes after an upgraded message's head.
    pub(crate) fn take_remaining(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.buffer)
    }

    fn fail(&mut self, (code, reason): Failure, position: usize) -> ParseError {
        self.state = State::Failed;
        ParseError {
            code,
            reason,
            bytes_parsed: self.consumed + position.saturating_sub(self.carried),
        }
    }

    fn consume(&mut self, count: usize) {
        self.buffer.drain(..count);
        self.consumed += count.saturating_sub(self.carried);
        self.carried = self.carried.saturating_sub(count);
    }

    /// Settle how the body of the head `next` just yielded is read.
    pub(crate) fn resolve_head(&mut self, outcome: HeadOutcome) {
        let State::AwaitingOutcome(framing) = self.state else {
            return;
        };
        self.state = match (outcome, framing) {
            (HeadOutcome::Upgrade, _) => State::Upgraded,
            (HeadOutcome::SkipBody, _) | (_, Framing::None) => State::Head,
            (_, Framing::Fixed(0)) => State::Head,
            (_, Framing::Fixed(length)) => State::Fixed(length),
            (_, Framing::Chunked) => State::ChunkSize,
            (_, Framing::UntilEof) => State::UntilEof,
            (_, Framing::Rejected(failure)) => State::Rejected(failure),
        };
    }

    /// Whether the parser waits for a message head: after `resolve_head`, the message just
    /// headed has no body to read and its end is due.
    pub(crate) fn at_message_start(&self) -> bool {
        self.state == State::Head
    }

    pub(crate) fn next(&mut self) -> Result<Option<Event>, ParseError> {
        match self.state {
            State::Head => self.head(),
            State::AwaitingOutcome(_) | State::Upgraded | State::Failed => Ok(None),
            State::Rejected(failure) => Err(self.fail(failure, 0)),
            State::Fixed(remaining) => Ok(self.body_piece(remaining, State::Fixed, State::BodyEnd)),
            State::BodyEnd => {
                self.state = State::Head;
                Ok(Some(Event::Complete(Vec::new())))
            }
            State::UntilEof => Ok(self.until_eof_piece()),
            State::ChunkSize => self.chunk_size(),
            State::ChunkData(remaining) => {
                Ok(self.body_piece(remaining, State::ChunkData, State::ChunkDataEnd))
            }
            State::ChunkDataEnd => self.chunk_data_end(),
            State::Trailers => self.trailers(),
        }
    }

    /// The next slice of a body with `remaining` bytes owed: `pending` names the state with
    /// the rest still owed, `done` the state once the body's last byte is out.
    fn body_piece(
        &mut self,
        remaining: usize,
        pending: fn(usize) -> State,
        done: State,
    ) -> Option<Event> {
        if self.buffer.is_empty() {
            return None;
        }
        let take = remaining.min(self.buffer.len());
        let body = self.buffer[..take].to_vec();
        self.consume(take);
        self.state = if take == remaining {
            done
        } else {
            pending(remaining - take)
        };
        Some(Event::Body(body))
    }

    /// A body read until EOF yields whatever the buffer holds.
    fn until_eof_piece(&mut self) -> Option<Event> {
        if self.buffer.is_empty() {
            return None;
        }
        Some(Event::Body(std::mem::take(&mut self.buffer)))
    }

    fn chunk_data_end(&mut self) -> Result<Option<Event>, ParseError> {
        if self.buffer.len() < CRLF.len() {
            return Ok(None);
        }
        if !self.buffer.starts_with(CRLF) {
            return Err(self.fail(failure::CHUNK_DATA_END, 0));
        }
        self.consume(CRLF.len());
        self.state = State::ChunkSize;
        self.next()
    }

    /// The end of input: a body read until EOF completes; any other unfinished message fails.
    pub(crate) fn finish(&mut self) -> Result<Option<Event>, ParseError> {
        match self.state {
            State::UntilEof => {
                self.state = State::Head;
                Ok(Some(Event::Complete(Vec::new())))
            }
            State::Head if self.buffer.is_empty() => Ok(None),
            State::Upgraded | State::Failed => Ok(None),
            _ => {
                let position = self.buffer.len();
                Err(self.fail(failure::INVALID_EOF, position))
            }
        }
    }

    fn head(&mut self) -> Result<Option<Event>, ParseError> {
        // A message may be preceded by empty lines (RFC 9112 2.2): llhttp's start state
        // skips each CR and LF before a request or a response.
        let blank = self
            .buffer
            .iter()
            .take_while(|byte| CRLF.contains(byte))
            .count();
        self.consume(blank);
        if self.buffer.is_empty() {
            return Ok(None);
        }
        if let Some(failure) = self.early_failure() {
            return Err(self.fail(failure, 1));
        }
        let Some(end) = find(&self.buffer, HEAD_END) else {
            if self.buffer.len() > self.max_header_size {
                let position = self.buffer.len();
                return Err(self.fail(failure::HEADER_OVERFLOW, position));
            }
            return Ok(None);
        };
        let head_length = end + HEAD_END.len();
        if head_length > self.max_header_size {
            // llhttp counts a head's size as each line ends: the first line past the limit.
            let position = line_ends(&self.buffer[..end])
                .find(|&line_end| line_end > self.max_header_size)
                .map_or(head_length, |line_end| line_end + 1);
            return Err(self.fail(failure::HEADER_OVERFLOW, position));
        }
        let parsed = parse_head(self.kind, &self.buffer[..end], self.lenient);
        let (head, framing) = match parsed.and_then(|(head, offsets)| self.framing(head, &offsets))
        {
            Ok(value) => value,
            Err((failure, position)) => return Err(self.fail(failure, position)),
        };
        self.consume(head_length);
        self.state = State::AwaitingOutcome(framing);
        Ok(Some(Event::Head(head)))
    }

    /// A failure the first bytes of a head already prove (llhttp fails as it reads them).
    fn early_failure(&self) -> Option<Failure> {
        let first_space = self.buffer.iter().position(|&byte| byte == b' ');
        let token_end = first_space.unwrap_or(self.buffer.len());
        let token = &self.buffer[..token_end];
        match self.kind {
            Kind::Request => {
                let known = HTTP_METHODS.iter().any(|method| {
                    let method = method.as_bytes();
                    if first_space.is_some() {
                        method == token
                    } else {
                        method.starts_with(token)
                    }
                });
                (!known).then_some(failure::INVALID_METHOD)
            }
            Kind::Response => {
                let prefix = HTTP_PREFIX.as_bytes();
                let compared = token.len().min(prefix.len());
                (token[..compared] != prefix[..compared]).then_some(failure::INVALID_CONSTANT)
            }
        }
    }

    fn chunk_size(&mut self) -> Result<Option<Event>, ParseError> {
        let line_end = find(&self.buffer, CRLF);
        let line = &self.buffer[..line_end.unwrap_or(self.buffer.len())];
        let digits_end = line
            .iter()
            .position(|&byte| byte == b';')
            .unwrap_or(line.len());
        let invalid = line[..digits_end]
            .iter()
            .position(|byte| !byte.is_ascii_hexdigit());
        if let Some(position) =
            invalid.or_else(|| (line_end.is_some() && digits_end == 0).then_some(0))
        {
            return Err(self.fail(failure::INVALID_CHUNK_SIZE, position));
        }
        let Some(end) = line_end else {
            return Ok(None);
        };
        let Some(size) = std::str::from_utf8(&line[..digits_end])
            .ok()
            .and_then(|digits| usize::from_str_radix(digits, CHUNK_SIZE_RADIX).ok())
        else {
            return Err(self.fail(failure::INVALID_CHUNK_SIZE, digits_end));
        };
        self.consume(end + CRLF.len());
        self.state = if size == 0 {
            State::Trailers
        } else {
            State::ChunkData(size)
        };
        self.next()
    }

    fn trailers(&mut self) -> Result<Option<Event>, ParseError> {
        if self.buffer.starts_with(CRLF) {
            self.consume(CRLF.len());
            self.state = State::Head;
            return Ok(Some(Event::Complete(Vec::new())));
        }
        let Some(end) = find(&self.buffer, HEAD_END) else {
            return Ok(None);
        };
        let trailers = match header_lines(&self.buffer[..end], 0, self.lenient) {
            Ok(lines) => lines.into_iter().map(|(header, _)| header).collect(),
            Err((failure, position)) => return Err(self.fail(failure, position)),
        };
        self.consume(end + HEAD_END.len());
        self.state = State::Head;
        Ok(Some(Event::Complete(trailers)))
    }
}

/// The status that switches protocols: the response is an upgrade.
const SWITCHING_PROTOCOLS: u16 = 101;
/// The final statuses whose responses have no body.
const NO_BODY_STATUSES: [u16; 2] = [204, 304];
const INFORMATIONAL: std::ops::Range<u16> = 100..200;

pub(crate) fn is_informational(status: u16) -> bool {
    INFORMATIONAL.contains(&status)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
#[path = "parser/tests.rs"]
mod tests;
