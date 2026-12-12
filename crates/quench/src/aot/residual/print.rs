//! `console.log`'s line in a residual image (`emit`), and an error's message: each value written by the support
//! object's line or text rows (`replay_support/edges.rs`), as the engine would print it.
use super::emit::{Emitter, Held};
use super::kinds::{Piece, RANK_INT32, RANK_NUMBER, RANK_OPTIONAL, Val};
use super::lower::{Edge, Key};
use quench_layers::engine::closed_code as code;
use quench_layers::engine::closed_code::ir;

/// Where a value's text goes: `console.log`'s line, or the message an error is built with.
#[derive(Clone, Copy)]
pub(super) enum Sink {
    Line,
    Text,
}

impl Sink {
    /// The edge rows that append bytes, an integer's digits and a binary64's `Number::toString`.
    fn edges(self) -> (Edge, Edge, Edge) {
        match self {
            Self::Line => (Edge::LineText, Edge::LineInteger, Edge::LineNumber),
            Self::Text => (Edge::TextBytes, Edge::TextInteger, Edge::TextNumber),
        }
    }
}

/// Writes the value `kind` of frame slot `slot` to `sink`.
pub(super) fn print(
    emitter: &mut Emitter<'_, '_>,
    sink: Sink,
    slot: usize,
    kind: &Val,
) -> Result<(), String> {
    let held = emitter.read(slot, kind);
    print_held(emitter, sink, held, kind)
}

/// Writes the value `kind`, held as `held`, to `sink`.
fn print_held(
    emitter: &mut Emitter<'_, '_>,
    sink: Sink,
    held: Held,
    kind: &Val,
) -> Result<(), String> {
    match (kind, held) {
        (Val::Text(value), _) => text(emitter, sink, &value.get()),
        (Val::Undefined, _) => text(emitter, sink, "undefined"),
        (Val::Bool(value), _) => text(emitter, sink, BOOLEAN_TEXTS[usize::from(!*value)]),
        (Val::Boolean, Held::Boolean(flag)) => either_text(emitter, sink, flag, BOOLEAN_TEXTS),
        (Val::Concat(pieces), _) => {
            for piece in pieces.get().iter() {
                self::piece(emitter, sink, piece)?;
            }
        }
        // A string value: its bytes past its length word.
        (Val::Str, Held::Pointer(string)) => {
            let (bytes, length) = code::string_text(emitter.b, string);
            write(emitter, sink, Held::Bytes(bytes, length))?;
        }
        (Val::Optional(..) | Val::NumberOptional(_), Held::Number(value, rank)) => {
            let number = match rank {
                RANK_OPTIONAL => code::optional_as_number(emitter.b, value),
                _ => value,
            };
            absent_or_number(emitter, sink, number);
        }
        (_, held) => write(emitter, sink, held)?,
    }
    Ok(())
}

/// Writes `texts[0]` where `flag` is nonzero, else `texts[1]`, choosing the bytes without a branch.
fn either_text(emitter: &mut Emitter<'_, '_>, sink: Sink, flag: ir::Value, texts: [&str; 2]) {
    let pointer = emitter.module.pointer;
    let [yes, no] = texts.map(|text| {
        emitter
            .data
            .address(emitter.b, text.as_bytes().to_vec(), pointer)
    });
    let bytes = code::nonzero_or(emitter.b, flag, yes, no);
    let [yes, no] = texts.map(|text| code::constant(emitter.b, pointer, text.len() as i64));
    let length = code::nonzero_or(emitter.b, flag, yes, no);
    emitter.edge_call(sink.edges().0, &[bytes, length]);
}

/// The texts ToString gives the booleans, `true`'s first.
const BOOLEAN_TEXTS: [&str; 2] = ["true", "false"];

/// Writes a Number-or-absent binary64: its number where it holds one, else `null` for `code::NULL_NUMBER` and
/// `undefined` for any other NaN, the texts ToString gives them.
fn absent_or_number(emitter: &mut Emitter<'_, '_>, sink: Sink, number: ir::Value) {
    let (present_block, absent_block, done) = (
        emitter.b.create_block(),
        emitter.b.create_block(),
        emitter.b.create_block(),
    );
    let present = code::present(emitter.b, number);
    code::branch(emitter.b, present, present_block, absent_block);
    for block in [present_block, absent_block] {
        emitter.b.seal_block(block);
    }
    emitter.b.switch_to_block(present_block);
    emitter.edge_call(sink.edges().2, &[number]);
    code::jump(emitter.b, done, &[]);
    emitter.b.switch_to_block(absent_block);
    let null = code::null_number(emitter.b, number);
    either_text(emitter, sink, null, ["null", "undefined"]);
    code::jump(emitter.b, done, &[]);
    emitter.b.seal_block(done);
    emitter.b.switch_to_block(done);
}

/// The string value (`Val::Str`) of the string `kind`, held as `held`: a text the build holds is its constant in the
/// image's data, its length word then its bytes; any other is the text the text rows write of it.
pub(super) fn string(
    emitter: &mut Emitter<'_, '_>,
    held: Held,
    kind: &Val,
) -> Result<ir::Value, String> {
    match (kind, held) {
        (Val::Str | Val::NullishStr, Held::Pointer(string)) => Ok(string),
        (Val::Text(value), _) => {
            let text = value.get();
            let flag = if text.is_ascii() {
                0
            } else {
                code::STRING_NON_ASCII
            };
            let mut bytes = (text.len() as u64 | flag).to_le_bytes().to_vec();
            bytes.extend_from_slice(text.as_bytes());
            // Word-aligned: a dynamic word tags the address in its low bits (`staged::residual_word::STRING_TAG`).
            let pointer = emitter.module.pointer;
            Ok(emitter.data.words(emitter.b, bytes, pointer))
        }
        (kind, held) if kind.string() => {
            emitter.edge_call(Edge::TextBegin, &[]);
            print_held(emitter, Sink::Text, held, kind)?;
            Ok(emitter.edge_call(Edge::TextString, &[])[0])
        }
        (kind, _) => Err(format!("{kind:?} held as a string")),
    }
}

/// Writes the Static `value` to `sink`.
pub(super) fn text(emitter: &mut Emitter<'_, '_>, sink: Sink, value: &str) {
    let pointer = emitter.module.pointer;
    let length = code::constant(emitter.b, pointer, value.len() as i64);
    let bytes = emitter
        .data
        .address(emitter.b, value.as_bytes().to_vec(), pointer);
    emitter.edge_call(sink.edges().0, &[bytes, length]);
}

fn piece(emitter: &mut Emitter<'_, '_>, sink: Sink, piece: &Piece) -> Result<(), String> {
    match piece {
        Piece::Text(value) => text(emitter, sink, value),
        Piece::Value { pc, side, kind } if kind.held_bytes() => {
            let (bytes, length) = (
                emitter.piece(Key::PieceBytes(*pc, *side)),
                emitter.piece(Key::PieceLength(*pc, *side)),
            );
            write(emitter, sink, Held::Bytes(bytes, length))?;
        }
        Piece::Value { pc, side, kind } => {
            let rank = kind.held_rank().ok_or("a string piece that is no number")?;
            let value = emitter.piece(Key::Piece(*pc, *side, rank));
            print_held(emitter, sink, Held::Number(value, rank), kind)?;
        }
    }
    Ok(())
}

/// Writes a number or an argument's bytes.
fn write(emitter: &mut Emitter<'_, '_>, sink: Sink, held: Held) -> Result<(), String> {
    let (bytes_edge, integer_edge, number_edge) = sink.edges();
    match held {
        Held::Bytes(bytes, length) => {
            emitter.edge_call(bytes_edge, &[bytes, length]);
        }
        Held::Number(value, RANK_INT32) => {
            let value = code::sign_extended(emitter.b, value);
            emitter.edge_call(integer_edge, &[value]);
        }
        Held::Number(value, rank) => {
            let value = emitter.widen(value, rank, RANK_NUMBER);
            emitter.edge_call(number_edge, &[value]);
        }
        _ => return Err("console.log of a value residual images do not print".into()),
    }
    Ok(())
}
