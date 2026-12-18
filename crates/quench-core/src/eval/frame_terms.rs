//! Continuations as data: a frame becomes its term when `shift` captures it, and a captured
//! term becomes frames again when `cont` is applied (see the module doc of `eval`).

use crate::kernel::{Fault, Machine};
use crate::term::{Store, T};

use super::Frame;

/// The term of a frame, as DSL code sees it inside a captured continuation.
pub fn frame_term(store: &mut Store, frame: Frame) -> T {
    match frame {
        Frame::If { then, els, env } => store.app("k-if", &[then, els, env]),
        Frame::Seq { forms, at, env } => {
            let rest = store.list(&forms[at + 1..]);
            store.app("k-seq", &[rest, env])
        }
        Frame::Let { name, inner, env } => store.app("k-let", &[name, inner, env]),
        Frame::Define { name } => store.app("k-define", &[name]),
        Frame::Reset => store.app("k-reset", &[]),
        Frame::Args { done, exprs, at, env } => {
            let rest = store.items(exprs).map(|items| items[at + 1..].to_vec()).unwrap_or_default();
            let (done, rest) = (store.list(&done), store.list(&rest));
            store.app("k-args", &[done, rest, env])
        }
    }
}

/// A frame from its term, as `frame_term` made it. The awaited value of an `Args` or `Seq`
/// frame read back is the placeholder `()` at position 0.
pub fn term_frame(m: &mut Machine, t: T) -> Result<Frame, Fault> {
    let bad = Fault::Syntax(t);
    let parts = m.store.items(t).ok_or(Fault::Syntax(t))?.to_vec();
    let tag = m.store.head(t).map(|s| m.store.name(s).to_owned()).unwrap_or_default();
    Ok(match (tag.as_str(), &parts[..]) {
        ("k-if", &[_, then, els, env]) => Frame::If { then, els, env },
        ("k-seq", &[_, rest, env]) => {
            let forms: Vec<T> = std::iter::once(m.store.nil).chain(items_of(m, rest)).collect();
            Frame::Seq { forms: forms.into(), at: 0, env }
        }
        ("k-let", &[_, name, inner, env]) => Frame::Let { name, inner, env },
        ("k-define", &[_, name]) => Frame::Define { name },
        ("k-reset", _) => Frame::Reset,
        ("k-args", &[_, done, rest, env]) => {
            let exprs: Vec<T> = std::iter::once(m.store.nil).chain(items_of(m, rest)).collect();
            let exprs = m.store.list(&exprs);
            Frame::Args { done: items_of(m, done).into(), exprs, at: 0, env }
        }
        _ => return Err(bad),
    })
}

fn items_of(m: &Machine, t: T) -> Vec<T> {
    m.store.items(t).unwrap_or(&[]).to_vec()
}
