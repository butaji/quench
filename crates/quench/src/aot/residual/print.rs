//! `console.log`'s line in a residual image (`emit`): each value written by the support
//! object's line rows (`replay_support/edges.rs`), as the engine would print it.
use super::emit::{Emitter, Held};
use super::kinds::{Piece, RANK_INT32, Val};
use super::lower::{Edge, Key};
use quench_layers::engine::closed_code as code;

/// Writes the value `kind` of frame slot `slot` to the line.
pub(super) fn print(emitter: &mut Emitter<'_, '_>, slot: usize, kind: &Val) -> Result<(), String> {
    match kind {
        Val::Text(text) => emitter.text(text),
        Val::Undefined => emitter.text("undefined"),
        Val::Concat(pieces) => {
            for piece in pieces.iter() {
                self::piece(emitter, piece)?;
            }
        }
        kind => {
            let held = emitter.read(slot, kind);
            write(emitter, held)?;
        }
    }
    Ok(())
}

fn piece(emitter: &mut Emitter<'_, '_>, piece: &Piece) -> Result<(), String> {
    match piece {
        Piece::Text(text) => emitter.text(text),
        Piece::Value {
            pc,
            side,
            kind: Val::Argument,
        } => {
            let (bytes, length) = (
                emitter.piece(Key::PieceBytes(*pc, *side)),
                emitter.piece(Key::PieceLength(*pc, *side)),
            );
            write(emitter, Held::Bytes(bytes, length))?;
        }
        Piece::Value { pc, side, kind } => {
            let rank = kind.rank().ok_or("a string piece that is no number")?;
            let value = emitter.piece(Key::Piece(*pc, *side, rank));
            write(emitter, Held::Number(value, rank))?;
        }
    }
    Ok(())
}

/// Writes a number (an int32 kind) or an argument's bytes.
fn write(emitter: &mut Emitter<'_, '_>, held: Held) -> Result<(), String> {
    match held {
        Held::Bytes(bytes, length) => {
            emitter.edge_call(Edge::LineText, &[bytes, length]);
        }
        Held::Number(value, RANK_INT32) => {
            let value = code::sign_extended(emitter.b, value);
            emitter.edge_call(Edge::LineInteger, &[value]);
        }
        _ => return Err("console.log of a value residual images do not print".into()),
    }
    Ok(())
}
