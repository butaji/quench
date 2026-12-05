//! The body framing and connection persistence of a parsed head, per llhttp: Content-Length,
//! chunked and read-until-EOF bodies, keep-alive and upgrade.

use super::*;

/// The framing-relevant header fields of a head, as llhttp collects them.
#[derive(Default)]
struct HeaderFacts {
    content_length: Option<usize>,
    transfer_encoding: Option<String>,
    connection_close: bool,
    connection_keep_alive: bool,
    connection_upgrade: bool,
    upgrade_header: bool,
    /// Where the latest framing header's value starts: llhttp reports a framing failure there.
    framing_at: usize,
}

impl HeaderFacts {
    fn content_length(&mut self, value: &str, at: usize) -> Result<(), (Failure, usize)> {
        if self.content_length.is_some() {
            return Err((failure::DUPLICATE_CONTENT_LENGTH, at));
        }
        if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err((failure::INVALID_CONTENT_LENGTH, at));
        }
        self.content_length = Some(
            value
                .parse::<usize>()
                .map_err(|_| (failure::INVALID_CONTENT_LENGTH, at))?,
        );
        self.framing_at = self.framing_at.max(at);
        Ok(())
    }

    fn transfer_encoding(&mut self, value: &str, at: usize) {
        self.framing_at = self.framing_at.max(at);
        if let Some(existing) = &mut self.transfer_encoding {
            existing.push(',');
            existing.push_str(value);
        } else {
            self.transfer_encoding = Some(value.to_owned());
        }
    }

    fn connection(&mut self, value: &str) {
        for token in value.split(',').map(str::trim) {
            self.connection_close |= token.eq_ignore_ascii_case("close");
            self.connection_keep_alive |= token.eq_ignore_ascii_case("keep-alive");
            self.connection_upgrade |= token.eq_ignore_ascii_case("upgrade");
        }
    }

    /// Whether the last transfer coding is `chunked`.
    fn is_chunked(&self) -> bool {
        self.transfer_encoding.as_deref().is_some_and(|value| {
            value
                .rsplit(',')
                .next()
                .is_some_and(|last| last.trim().eq_ignore_ascii_case("chunked"))
        })
    }
}

/// Each header's framing field, in wire order; `offsets` holds where each value starts.
fn header_facts(head: &Head, offsets: &[usize]) -> Result<HeaderFacts, (Failure, usize)> {
    let mut facts = HeaderFacts::default();
    for ((name, value), &at) in head.headers.iter().zip(offsets) {
        if name.eq_ignore_ascii_case("content-length") {
            facts.content_length(value, at)?;
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            facts.transfer_encoding(value, at);
        } else if name.eq_ignore_ascii_case("connection") {
            facts.connection(value);
        } else if name.eq_ignore_ascii_case("upgrade") {
            facts.upgrade_header = true;
        }
    }
    Ok(facts)
}

impl Parser {
    /// The head's body framing and connection persistence, per llhttp.
    /// `offsets` holds where each header's value starts, the position llhttp reports a
    /// header's framing failure at.
    pub(super) fn framing(
        &self,
        mut head: Head,
        offsets: &[usize],
    ) -> Result<(Head, Framing), (Failure, usize)> {
        let facts = header_facts(&head, offsets)?;
        if facts.transfer_encoding.is_some() && facts.content_length.is_some() {
            return Err((failure::TRANSFER_ENCODING_WITH_LENGTH, facts.framing_at));
        }
        head.upgrade = match self.kind {
            Kind::Request => {
                (facts.connection_upgrade && facts.upgrade_header) || head.method == "CONNECT"
            }
            Kind::Response => head.status == SWITCHING_PROTOCOLS,
        };
        let framing = self.body_framing(&head, &facts);
        head.keep_alive = keeps_alive(&head, &facts) && framing != Framing::UntilEof;
        Ok((head, framing))
    }

    /// Whether the head's message has no body whatever its headers say.
    fn has_no_body(&self, head: &Head) -> bool {
        self.kind == Kind::Response
            && (self.head_request
                || is_informational(head.status)
                || NO_BODY_STATUSES.contains(&head.status))
    }

    fn body_framing(&self, head: &Head, facts: &HeaderFacts) -> Framing {
        let chunked = facts.is_chunked();
        if self.has_no_body(head) {
            Framing::None
        } else if self.kind == Kind::Request && facts.transfer_encoding.is_some() && !chunked {
            Framing::Rejected(failure::INVALID_TRANSFER_ENCODING)
        } else if chunked {
            Framing::Chunked
        } else if let Some(length) = facts.content_length {
            Framing::Fixed(length)
        } else if self.kind == Kind::Response {
            Framing::UntilEof
        } else {
            Framing::None
        }
    }
}

/// Whether the connection persists past the message: HTTP/1.1 keeps it unless `close`,
/// older versions only with `keep-alive`.
fn keeps_alive(head: &Head, facts: &HeaderFacts) -> bool {
    if head.major > 0 && head.minor > 0 {
        !facts.connection_close
    } else {
        facts.connection_keep_alive
    }
}
