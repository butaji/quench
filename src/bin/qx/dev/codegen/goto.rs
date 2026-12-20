//! `label` and `goto` as Rust: a sequence holding labels is a state machine, one state per
//! label-delimited segment, in a labelled loop; `(goto name)` sets the state of `name`'s segment
//! and continues that loop. Labels are visible in their sequence and the sequences nested in it,
//! within one function (the bytecode compiler's rules).

use ql::block::Ref;
use crate::dev::codegen::emit::{Emit, R};
use crate::dev::codegen::tokens::{T, block, ident, t};

const LABEL: &str = "label";

impl<'f> Emit<'f> {
    /// The name of the label `f` declares.
    fn label_of(&self, f: Ref) -> Option<&'f str> {
        match self.src.form(f)? {
            (LABEL, &[name]) => self.src.sym(name),
            _ => None,
        }
    }

    pub fn has_labels(&self, forms: &[Ref]) -> bool {
        forms.iter().any(|&f| self.label_of(f).is_some())
    }

    /// Makes the labels of `forms` visible: each names the state of the segment it starts.
    fn declare_labels(&mut self, forms: &[Ref], lp: &str, st: &str) {
        let names: Vec<&str> = forms.iter().filter_map(|&f| self.label_of(f)).collect();
        let labels = names.into_iter().enumerate().map(|(i, name)| (name.to_string(), lp.to_string(), st.to_string(), i + 1));
        self.cur().labels.extend(labels);
    }

    /// `forms` (holding labels) as a state machine: its last segment's last value.
    pub fn labelled(&mut self, forms: &[Ref], tail: bool) -> R<T> {
        let segments: Vec<&[Ref]> = forms.split(|&f| self.label_of(f).is_some()).collect();
        let (lp, st) = (self.fresh("g"), self.fresh("st"));
        let visible = self.cur().labels.len();
        self.declare_labels(forms, &lp, &st);
        let last = segments.len() - 1;
        let mut arms = t();
        for (i, seg) in segments.iter().enumerate() {
            let arm = match i == last {
                true => t().id("break").label(&lp).paren(t().brace(self.straight(seg, tail)?)).p(";"),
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
