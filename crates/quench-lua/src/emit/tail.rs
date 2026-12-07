//! Proper tail calls: `return f(args)` loops back into the running function when the callee is
//! that function, rebinding its parameters by Lua's adjustment.

use super::{Emitter, SelfTail};
use crate::ast::Expr;
use crate::Error;

impl Emitter<'_> {
    /// A tail call may loop back into the running function: it has fixed parameters.
    pub(super) fn self_tail_candidate(&self) -> bool {
        self.frames.last().is_some_and(|frame| frame.tail.is_some())
    }

    /// `return f(args)` (or `return o:m(args)`): callee then arguments into temporaries; when
    /// the callee is the running function, rebind its parameters and loop. A multi-value last
    /// argument fills the parameters past the fixed ones by Lua's adjustment (`Spread`).
    pub(super) fn self_tail(&mut self, callee: &Expr, method: Option<&String>, args: &[Expr]) -> Result<String, Error> {
        let f = self.temp();
        let (mut out, mut values) = self.tail_callee(&f, callee, method)?;
        let spread = self.tail_arguments(args, &mut out, &mut values)?;
        let frame = self.frames.last_mut().expect("a self tail candidate");
        let tail = frame.tail.as_mut().expect("a self tail candidate");
        tail.used = true;
        let bound = spread.as_ref().map_or_else(|| values.clone(), |s| s.adjusted(&values, tail.params.len()));
        out.push_str(&self_tail_rebind(&frame.name, tail, &f, &bound, spread.as_ref().is_some_and(Spread::opens_window)));
        let call = spread.map_or_else(|| format!("{f}({})", values.join(", ")), |s| s.call(&f, &values));
        out.push_str(&format!("return {call};\n"));
        Ok(out)
    }

    /// The fixed arguments into temporaries appended to `values`, their statements to `out`; a
    /// multi-value last argument as the `Spread` it fills the remaining parameters from.
    fn tail_arguments(
        &mut self,
        args: &[Expr],
        out: &mut String,
        values: &mut Vec<String>,
    ) -> Result<Option<Spread>, Error> {
        let tail_multi = args.last().is_some_and(Expr::is_multi);
        for arg in &args[..args.len() - usize::from(tail_multi)] {
            let t = self.temp();
            out.push_str(&format!("{t} = {};\n", self.expr(arg)?));
            values.push(t);
        }
        match args.last().filter(|_| tail_multi) {
            Some(last) => self.spread(last, out).map(Some),
            None => Ok(None),
        }
    }

    /// The callee assigned to `f`; for a method call, its receiver first, which is the first
    /// argument value. Returns the statements and those values.
    fn tail_callee(&mut self, f: &str, callee: &Expr, method: Option<&String>) -> Result<(String, Vec<String>), Error> {
        match method {
            Some(name) => {
                let o = self.temp();
                let out = format!("{o} = {};\n{f} = {o}{};\n", self.expr(callee)?, super::property(name.as_bytes()));
                Ok((out, vec![o]))
            }
            None => Ok((format!("{f} = {};\n", self.expr(callee)?), Vec::new())),
        }
    }

    /// A multi-value last argument as a `Spread`: a call's first result into a temporary, its
    /// statement appended to `out`.
    fn spread(&mut self, last: &Expr, out: &mut String) -> Result<Spread, Error> {
        if let Expr::Vararg = last {
            return Ok(Spread::Vararg);
        }
        let t = self.temp();
        out.push_str(&format!("{t} = {};\n", self.call_raw(last)?));
        Ok(Spread::Results(t))
    }
}

/// The self tail call's dispatch: when the callee `f` is the running function, rebind its
/// parameters to the `values` and loop.
fn self_tail_rebind(name: &str, tail: &SelfTail, f: &str, values: &[String], closes_window: bool) -> String {
    let rebind: String = tail
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| format!("{p} = {}; ", values.get(i).map_or("undefined", String::as_str)))
        .collect();
    let close = if closes_window { "$n = 1; " } else { "" };
    format!("if ({f} === {name}) {{ {rebind}{close}continue {name}; }}\n")
}

/// A tail call's multi-value last argument: the enclosing vararg list, or a call's results
/// (its first value in a temporary, all of them in `$r` with their count in `$n`).
enum Spread {
    Vararg,
    Results(String),
}

impl Spread {
    /// The value each of `params` parameters takes: the fixed `values`, then the spread's
    /// values in order, `undefined` (nil) past its end.
    fn adjusted(&self, values: &[String], params: usize) -> Vec<String> {
        let extra = (values.len()..params).map(|index| index - values.len()).map(|i| match self {
            Self::Vararg => format!("$va[{i}]"),
            Self::Results(first) if i == 0 => first.clone(),
            Self::Results(_) => format!("($n > {i} ? $r[{i}] : undefined)"),
        });
        values.iter().cloned().chain(extra).collect()
    }

    /// Whether reading the spread leaves the multi-value window open, to be closed on the loop.
    fn opens_window(&self) -> bool {
        matches!(self, Self::Results(_))
    }

    /// The call of `f` with the fixed `values` and every value of the spread.
    fn call(&self, f: &str, values: &[String]) -> String {
        let fixed = values.join(", ");
        let sep = if values.is_empty() { "" } else { ", " };
        match self {
            Self::Vararg => format!("{f}({fixed}{sep}...$va)"),
            Self::Results(first) => {
                format!("$n === 1 ? {f}({fixed}{sep}{first}) : ($n = 1, {f}({fixed}{sep}...$r))")
            }
        }
    }
}
