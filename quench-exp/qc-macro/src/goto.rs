//! `label` and `goto` as Rust: a sequence holding labels is a state machine, one state per
//! label-delimited segment, in a labelled loop; `(goto name)` sets the state of `name`'s segment
//! and continues that loop. Labels are visible in their sequence and the sequences nested in it,
//! within one function (the bytecode compiler's rules, `compile/goto.rs`).

use crate::emit::{Emit, R};
use crate::tokens::{T, block, ident, t};
use crate::tree::Tree;

const LABEL: &str = "label";

/// The name of the label `f` declares.
fn label_of(f: &Tree) -> Option<&str> {
    match f {
        Tree::List(items) => match items.as_slice() {
            [Tree::Sym(h), Tree::Sym(name)] if h == LABEL => Some(name),
            _ => None,
        },
        _ => None,
    }
}

pub fn has_labels(forms: &[Tree]) -> bool {
    forms.iter().any(|f| label_of(f).is_some())
}

impl Emit<'_> {
    /// `forms` (holding labels) as a state machine: its last segment's last value.
    pub fn labelled(&mut self, forms: &[Tree], tail: bool) -> R<T> {
        let segments: Vec<&[Tree]> = forms.split(|f| label_of(f).is_some()).collect();
        let (lp, st) = (self.fresh("g"), self.fresh("st"));
        let visible = self.cur().labels.len();
        for (i, name) in forms.iter().filter_map(label_of).enumerate() {
            self.cur().labels.push((name.to_string(), lp.clone(), st.clone(), i + 1));
        }
        let last = segments.len() - 1;
        let mut arms = t();
        for (i, seg) in segments.iter().enumerate() {
            let arm = match i == last {
                true => t().id("break").label(&lp).add(self.straight(seg, tail)?).p(";"),
                false => self.effects(seg)?.id(&st).p("=").usize(i + 1).p(";"),
            };
            arms = arms.usize(i).p("=>").brace(arm);
        }
        self.cur().labels.truncate(visible);
        let arms = arms.id("_").p("=>").id("unreachable").p("!").paren(t()).p(",");
        let machine = t().label(&lp).p(":").id("loop").brace(t().id("match").id(&st).brace(arms));
        let init = t().id("let").id("mut").id(&st).p(":").id("usize").p("=").usize(0).p(";");
        Ok(block(init, machine))
    }

    /// `(goto name)`: to the state of `name`'s segment.
    pub fn goto(&mut self, name: &str) -> R<T> {
        let labels = &self.cur().labels;
        let (_, lp, st, i) = labels.iter().rev().find(|l| l.0 == name).cloned().ok_or_else(|| format!("qc native: no visible label {name}"))?;
        Ok(t().brace(ident(&st).p("=").usize(i).p(";").id("continue").label(&lp).p(";")))
    }
}
