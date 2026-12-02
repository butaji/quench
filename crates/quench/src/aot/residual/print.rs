//! `console.log`'s line in a residual image (`emit`), and an error's message: each value written by the support
//! object's line or text rows (`replay_support/edges.rs`), as the engine would print it.
use super::emit::{Emitter, Held};
use super::kinds::{Piece, Val, RANK_INT32, RANK_NUMBER};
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
        (Val::Text(value), _) => text(emitter, sink, value),
        (Val::Undefined, _) => text(emitter, sink, "undefined"),
        (Val::Concat(pieces), _) => {
            for piece in pieces.iter() {
                self::piece(emitter, sink, piece)?;
            }
        }
        // A string value: its bytes past its length word.
        (Val::Str, Held::Pointer(string)) => {
            let length = quench_layers::engine::closed::field_read(
                emitter.b,
                string,
                quench_runtime::staged::sealed::Place::word(
                    0,
                    quench_runtime::staged::sealed::Held::Word,
                ),
            );
            let bytes = code::string_bytes(emitter.b, string);
            write(emitter, sink, Held::Bytes(bytes, length))?;
        }
        (_, held) => write(emitter, sink, held)?,
    }
    Ok(())
}

/// The string value (`Val::Str`) of the string `kind`, held as `held`: a text the build holds is its constant in the
/// image's data, its length word then its bytes; any other is the text the text rows write of it.
pub(super) fn string(
    emitter: &mut Emitter<'_, '_>,
    held: Held,
    kind: &Val,
) -> Result<ir::Value, String> {
    match (kind, held) {
        (Val::Str, Held::Pointer(string)) => Ok(string),
        (Val::Text(value), _) => {
            let mut bytes = (value.len() as u64).to_le_bytes().to_vec();
            bytes.extend_from_slice(value.as_bytes());
            let pointer = emitter.module.pointer;
            Ok(emitter.data.address(emitter.b, bytes, pointer))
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
fn text(emitter: &mut Emitter<'_, '_>, sink: Sink, value: &str) {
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
            let rank = kind.rank().ok_or("a string piece that is no number")?;
            let value = emitter.piece(Key::Piece(*pc, *side, rank));
            write(emitter, sink, Held::Number(value, rank))?;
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
