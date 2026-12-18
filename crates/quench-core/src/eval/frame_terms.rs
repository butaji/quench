//! Continuations as data: a frame becomes its term when `shift` captures it, and a captured
//! term becomes frames again when `cont` is applied (see the module doc of `eval`).

use crate::kernel::{Fault, Heads, Machine};
use crate::term::{Store, Sym, T};

use super::Frame;

/// The term of a frame, as DSL code sees it inside a captured continuation.
pub fn frame_term(store: &mut Store, h: Heads, frame: Frame) -> T {
    match frame {
        Frame::If { then, els, env } => store.app_sym(h.k_if, &[then, els, env]),
        Frame::Seq { forms, at, env } => {
            let rest = store.list(&forms[at + 1..]);
            store.app_sym(h.k_seq, &[rest, env])
        }
        Frame::Let { name, inner, env } => store.app_sym(h.k_let, &[name, inner, env]),
        Frame::Define { name } => store.app_sym(h.k_define, &[name]),
        Frame::Reset => store.app_sym(h.k_reset, &[]),
        Frame::Args { done, exprs, at, env } => {
            let rest = store.items(exprs).map(|items| items[at + 1..].to_vec()).unwrap_or_default();
            let (done, rest) = (store.list(&done), store.list(&rest));
            store.app_sym(h.k_args, &[done, rest, env])
        }
    }
}

/// The kind of a continuation term, from its head.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    If,
    Seq,
    Let,
    Define,
    Reset,
    Args,
}

fn kind(h: &Heads, head: Option<Sym>) -> Option<Kind> {
    let head = head?;
    Some(match head {
        s if s == h.k_if => Kind::If,
        s if s == h.k_seq => Kind::Seq,
        s if s == h.k_let => Kind::Let,
        s if s == h.k_define => Kind::Define,
        s if s == h.k_reset => Kind::Reset,
        s if s == h.k_args => Kind::Args,
        _ => return None,
    })
}

/// A frame from its term, as `frame_term` made it. The awaited value of an `Args` or `Seq`
/// frame read back is the placeholder `()` at position 0.
pub fn term_frame(m: &mut Machine, t: T) -> Result<Frame, Fault> {
    let bad = Fault::Syntax(t);
    let parts = m.store.items(t).ok_or(Fault::Syntax(t))?.to_vec();
    let kind = kind(&super::heads(m), m.store.head(t));
    Ok(match (kind, &parts[..]) {
        (Some(Kind::If), &[_, then, els, env]) => Frame::If { then, els, env },
        (Some(Kind::Seq), &[_, rest, env]) => {
            let forms: Vec<T> = std::iter::once(m.store.nil).chain(items_of(m, rest)).collect();
            Frame::Seq { forms: forms.into(), at: 0, env }
        }
        (Some(Kind::Let), &[_, name, inner, env]) => Frame::Let { name, inner, env },
        (Some(Kind::Define), &[_, name]) => Frame::Define { name },
        (Some(Kind::Reset), _) => Frame::Reset,
        (Some(Kind::Args), &[_, done, rest, env]) => {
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
