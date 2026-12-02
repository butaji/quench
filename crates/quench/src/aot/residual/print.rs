//! `console.log`'s line in a residual image (`emit`), and an error's message: each value written by the support
//! object's line or text rows (`replay_support/edges.rs`), as the engine would print it.
use super::emit::{Emitter, Held};
use super::kinds::{Piece, Val, RANK_INT32, RANK_NUMBER};
use super::lower::{Edge, Key};
use quench_layers::engine::closed_code as code;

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
    match kind {
        Val::Text(value) => text(emitter, sink, value),
        Val::Undefined => text(emitter, sink, "undefined"),
        Val::Concat(pieces) => {
            for piece in pieces.iter() {
                self::piece(emitter, sink, piece)?;
            }
        }
        kind => {
            let held = emitter.read(slot, kind);
            write(emitter, sink, held)?;
        }
    }
    Ok(())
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
