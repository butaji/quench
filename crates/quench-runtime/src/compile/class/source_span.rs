//! The source span of a class method, found from its text: the span from its start to its key,
//! less the trivia and a leading `static` before the key.
use super::*;

pub(in crate::compile) fn class_method_source_span(
    mut text: &str,
    span: Span,
    key_start: u32,
) -> Option<Span> {
    let mut start = span.start as usize;
    let key_start = key_start as usize;
    if start > key_start || key_start > text.len() {
        return None;
    }
    text = text.get(start..key_start)?;
    let leading = skip_source_trivia(text, 0);
    start += leading;
    text = text.get(leading..)?;
    if text.starts_with("static")
        && text
            .as_bytes()
            .get("static".len())
            .is_none_or(|byte| !is_identifier_continue(*byte))
    {
        let after_static = "static".len();
        start += skip_source_trivia(text, after_static);
    }
    Some(Span::new(u32::try_from(start).ok()?, span.end))
}

fn skip_source_trivia(text: &str, mut offset: usize) -> usize {
    const COMMENT_PREFIX_LEN: usize = 2;
    const BLOCK_COMMENT_SUFFIX_LEN: usize = 2;
    let bytes = text.as_bytes();
    loop {
        while bytes
            .get(offset)
            .is_some_and(|byte| byte.is_ascii_whitespace())
        {
            offset += 1;
        }
        match (bytes.get(offset), bytes.get(offset + 1)) {
            (Some(b'/'), Some(b'*')) => {
                let Some(end) = text
                    .get(offset + COMMENT_PREFIX_LEN..)
                    .and_then(|tail| tail.find("*/"))
                else {
                    return offset;
                };
                offset += end + COMMENT_PREFIX_LEN + BLOCK_COMMENT_SUFFIX_LEN;
            }
            (Some(b'/'), Some(b'/')) => {
                let end = text
                    .get(offset + COMMENT_PREFIX_LEN..)
                    .and_then(|tail| tail.find(['\n', '\r']))
                    .map_or(text.len(), |end| offset + COMMENT_PREFIX_LEN + end);
                offset = end;
            }
            _ => return offset,
        }
    }
}

fn is_identifier_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$')
}
