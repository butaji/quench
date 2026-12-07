//! Calls, returns, and every place where Lua adjusts an expression list (manual §2.5).

use super::{local_name, Emitter};
use crate::ast::{Block, Expr, Var};
use crate::Error;

/// The values a generic `for` takes from its explist: iterator function, state, control.
const GENERIC_FOR_STATE: usize = 3;

/// How names after an adjusted list's last value are filled.
pub(super) struct Fill {
    kind: FillKind,
    /// Expressions past the target count, evaluated for their effects.
    discarded: Vec<String>,
}

enum FillKind {
    /// Missing names stay nil.
    Nothing,
    /// The last value was a raw call: the rest come from its results, then `$n` resets.
    Results { reset: bool },
    /// The rest come from the varargs after `offset`.
    Vararg { offset: usize },
}

impl Fill {
    pub(super) fn fill(&self, names: &[String]) -> String {
        let mut out: String = self.discarded.iter().map(|d| format!("{d};\n")).collect();
        match self.kind {
            FillKind::Nothing => {}
            FillKind::Vararg { offset } => {
                for (index, name) in names.iter().enumerate() {
                    out.push_str(&format!("{name} = $va[{}];\n", offset + index));
                }
            }
            FillKind::Results { reset } if names.is_empty() => {
                if reset {
                    out.push_str("$n = 1;\n");
                }
            }
            FillKind::Results { .. } => {
                let loads: Vec<String> = names
                    .iter()
                    .enumerate()
                    .map(|(index, name)| format!("{name} = $r[{}];", index + 1))
                    .collect();
                out.push_str(&format!("if ($n !== 1) {{ {} $n = 1; }}\n", loads.join(" ")));
            }
        }
        out
    }
}

impl Emitter<'_> {
    /// Values for the first `count` targets of `exprs`, and how the rest are filled.
    pub(super) fn adjusted(&mut self, exprs: &[Expr], count: usize) -> Result<(Vec<String>, Fill), Error> {
        let mut values = Vec::new();
        let mut kind = FillKind::Nothing;
        let mut discarded = Vec::new();
        for (index, expr) in exprs.iter().enumerate() {
            let last = index + 1 == exprs.len();
            if index >= count {
                discarded.push(self.discard(expr)?);
            } else if last && matches!(expr, Expr::Vararg) {
                kind = FillKind::Vararg { offset: 0 };
                if values.len() < count {
                    values.push("$va[0]".into());
                    kind = FillKind::Vararg { offset: 1 };
                }
            } else if last && expr.is_multi() && self.facts.multi_possible {
                values.push(self.call_raw(expr)?);
                kind = FillKind::Results { reset: true };
            } else {
                values.push(self.expr(expr)?);
            }
        }
        Ok((values, Fill { kind, discarded }))
    }

    /// An expression evaluated only for its effects.
    fn discard(&mut self, expr: &Expr) -> Result<String, Error> {
        if expr.is_multi() && !matches!(expr, Expr::Vararg) {
            let call = self.call_raw(expr)?;
            return Ok(if self.facts.multi_possible { format!("{call}, $n = 1") } else { call });
        }
        self.expr(expr)
    }

    pub(super) fn call_statement(&mut self, expr: &Expr) -> Result<String, Error> {
        Ok(format!("{};\n", self.discard(expr)?))
    }

    /// A call truncated to its first value.
    pub(super) fn call_single(&mut self, expr: &Expr) -> Result<String, Error> {
        let call = self.call_raw(expr)?;
        if !self.facts.multi_possible {
            return Ok(call);
        }
        let temp = self.temp();
        Ok(format!("({temp} = {call}, $n = 1, {temp})"))
    }

    /// A call whose results stay in the multi-value window for the consumer to read.
    pub(super) fn call_raw(&mut self, expr: &Expr) -> Result<String, Error> {
        match expr {
            Expr::Call(callee, args) if self.is_literal_setmetatable(callee, args) => {
                let (Expr::Table(fields), mt) = (&args[0], &args[1]) else { unreachable!() };
                let mt = self.expr(mt)?;
                self.table(fields, Some(&mt))
            }
            Expr::Call(callee, args) => {
                let callee = match &**callee {
                    Expr::Index(..) => format!("({})", self.expr(callee)?),
                    _ => self.expr(callee)?,
                };
                self.apply(callee, None, args)
            }
            Expr::Method(object, name, args) => {
                let suffix = super::property(name.as_bytes());
                if Self::reusable_local(object) {
                    let object = self.expr(object)?;
                    return self.apply(format!("{object}{suffix}"), Some(object), args);
                }
                let o = self.temp();
                let object = self.expr(object)?;
                self.apply(format!("({o} = {object}){suffix}"), Some(o), args)
            }
            Expr::Vararg => Ok("($r = $va, $n = $va.length, $va[0])".into()),
            _ => self.expr(expr),
        }
    }

    /// `setmetatable({static fields}, local)`, where the library's `setmetatable` is meant: the
    /// global table is the shared one and the chunk never assigns the name.
    fn is_literal_setmetatable(&self, callee: &Expr, args: &[Expr]) -> bool {
        let [Expr::Table(fields), mt] = args else { return false };
        !self.environments()
            && matches!(callee, Expr::Global(name) if name == "setmetatable" && !self.facts.global_assigned(name))
            && matches!(mt, Expr::Local(_))
            && fields.iter().all(|f| match f {
                crate::ast::Field::Positional(v) => !v.is_multi(),
                crate::ast::Field::Named(k, _) => super::name_key(k).is_some() || matches!(k, Expr::Num(_)),
            })
    }

    fn reusable_local(expr: &Expr) -> bool {
        matches!(expr, Expr::Local(_))
    }

    /// `callee(receiver?, args...)`, spreading a multi-value last argument.
    fn apply(&mut self, callee: String, receiver: Option<String>, args: &[Expr]) -> Result<String, Error> {
        let tail_multi = args.last().is_some_and(Expr::is_multi);
        let fixed = &args[..args.len() - usize::from(tail_multi)];
        let mut values: Vec<String> = receiver.into_iter().collect();
        for arg in fixed {
            values.push(self.expr(arg)?);
        }
        match args.last() {
            Some(Expr::Vararg) if tail_multi => values.push("...$va".into()),
            Some(last) if tail_multi && self.facts.multi_possible => return self.apply_spread(callee, values, last),
            Some(last) if tail_multi => values.push(self.call_raw(last)?),
            _ => {}
        }
        Ok(self.invoke(&callee, &values.join(", ")))
    }

    /// A call whose last argument is a call: evaluate callee and arguments in order into
    /// temporaries, then pass one value, or all of the inner call's results.
    fn apply_spread(&mut self, callee: String, values: Vec<String>, last: &Expr) -> Result<String, Error> {
        let f = self.temp();
        let mut binds = vec![format!("{f} = {callee}")];
        let mut names = Vec::new();
        for value in values {
            let t = self.temp();
            binds.push(format!("{t} = {value}"));
            names.push(t);
        }
        let v = self.temp();
        binds.push(format!("{v} = {}", self.call_raw(last)?));
        let fixed = names.join(", ");
        let sep = if names.is_empty() { "" } else { ", " };
        let one = self.invoke(&f, &format!("{fixed}{sep}{v}"));
        let all = self.invoke(&f, &format!("{fixed}{sep}...$r"));
        Ok(format!("({}, $n === 1 ? {one} : ($n = 1, {all}))", binds.join(", ")))
    }

    pub(super) fn return_stat(&mut self, exprs: &[Expr]) -> Result<String, Error> {
        match exprs {
            [] => Ok("$r = $none; $n = 0; return;\n".into()),
            [Expr::Call(callee, args)] if self.self_tail_candidate() && !self.is_literal_setmetatable(callee, args) => self.self_tail(callee, None, args),
            [Expr::Method(object, name, args)] if self.self_tail_candidate() => {
                self.self_tail(object, Some(name), args)
            }
            [single] if single.is_multi() => Ok(format!("return {};\n", self.call_raw(single)?)),
            [single] => Ok(format!("return {};\n", self.expr(single)?)),
            _ => self.return_list(exprs),
        }
    }

    /// `return a, b, …`: all values into `$r`, their count into `$n`, the first returned.
    fn return_list(&mut self, exprs: &[Expr]) -> Result<String, Error> {
        let (last, fixed) = exprs.split_last().expect("a list of two or more");
        let mut out = String::new();
        let mut names = Vec::new();
        for expr in fixed {
            let t = self.temp();
            out.push_str(&format!("{t} = {};\n", self.expr(expr)?));
            names.push(t);
        }
        let list = names.join(", ");
        if last.is_multi() {
            let v = self.temp();
            out.push_str(&format!("{v} = {};\n", self.call_raw(last)?));
            out.push_str(&format!("$r = $n === 1 ? [{list}, {v}] : [{list}, ...$r];\n"));
        } else {
            out.push_str(&format!("$r = [{list}, {}];\n", self.expr(last)?));
        }
        out.push_str("$n = $r.length;\n");
        out.push_str(&format!("return {};\n", names[0]));
        Ok(out)
    }

    /// A table's multi-value last positional field: one value, or all results from `position + 1`.
    pub(super) fn spread_tail(&mut self, object: String, position: u32, value: &Expr) -> Result<String, Error> {
        let t = self.temp();
        let at = position + 1;
        if matches!(value, Expr::Vararg) {
            return Ok(format!("({t} = {object}, $fill({t}, {at}, $va), {t})"));
        }
        if !self.facts.multi_possible {
            return Ok(format!("({t} = {object}, {t}[{at}] = {}, {t})", self.call_raw(value)?));
        }
        let v = self.temp();
        let call = self.call_raw(value)?;
        Ok(format!(
            "({t} = {object}, {v} = {call}, $n === 1 ? {t}[{at}] = {v} : ($fill({t}, {at}, $r), $n = 1), {t})"
        ))
    }

    /// `for vars in f, s, c do … end`, with the library's `ipairs` and `pairs` iterators
    /// walked in place: an array index, or a snapshot of the table's keys. The loop head runs at
    /// `line`, the explist's (`lparser.c` forlist).
    pub(super) fn generic_for(&mut self, vars: &[Var], exprs: &[Expr], body: &Block, line: u32) -> Result<String, Error> {
        let state = IterState::new(self);
        let (values, fill) = self.adjusted(exprs, GENERIC_FOR_STATE)?;
        let names: Vec<String> = vars.iter().map(local_name).collect();
        let mut out = state.init(&values, &fill);
        out.push_str(&state.dispatch());
        let next = self.invoke(&state.func, &format!("{}, {}", state.state, state.control));
        out.push_str(&format!("/*@{line}*/ for (;;) {{\n{}{}}}\n", state.step(&names, &next), self.block(body)?));
        Ok(format!("{{\n{out}}}\n"))
    }
}

/// The temporaries a generic `for` keeps its iterator in: the function, state and control
/// values, the dispatch kind (1 for `ipairs`, 2 for `pairs`, 0 for any other iterator), and the
/// snapshot of a table's keys with the cursor into it.
struct IterState {
    func: String,
    state: String,
    control: String,
    kind: String,
    keys: String,
    at: String,
}

impl IterState {
    fn new(emitter: &mut Emitter<'_>) -> Self {
        IterState {
            func: emitter.temp(),
            state: emitter.temp(),
            control: emitter.temp(),
            kind: emitter.temp(),
            keys: emitter.temp(),
            at: emitter.temp(),
        }
    }

    /// The iterator values from the explist, the missing ones filled as Lua adjusts them.
    fn init(&self, values: &[String], fill: &Fill) -> String {
        let slots = [&self.func, &self.state, &self.control];
        let mut out = String::new();
        for (slot, value) in slots.iter().zip(values) {
            out.push_str(&format!("{slot} = {value};\n"));
        }
        let rest: Vec<String> = slots[values.len().min(GENERIC_FOR_STATE)..].iter().map(|slot| (*slot).clone()).collect();
        for slot in &rest {
            out.push_str(&format!("{slot} = undefined;\n"));
        }
        out.push_str(&fill.fill(&rest));
        out
    }

    /// Choose the dispatch kind, and snapshot a table's keys for the `pairs` walk.
    fn dispatch(&self) -> String {
        let IterState { func: f, state: s, control: c, kind, keys, at } = self;
        format!(
            "{kind} = {f} === $inext ? 1 : {f} === $next && {c} === undefined ? 2 : 0;\n\
             if ({kind} === 2) {{ {keys} = $keys({s}); {at} = 0; }}\n"
        )
    }

    /// One iteration of the loop head: the loop variables, or `break` at the end; `next` is
    /// the call of a general iterator.
    fn step(&self, names: &[String], next: &str) -> String {
        // A lone loop variable binds the key only.
        const KEY_AND_VALUE: usize = 2;
        let IterState { func: _, state: s, control: c, kind, keys, at } = self;
        let k = &names[0];
        let mut step = format!("let {};\n", names.join(", "));
        step.push_str(&format!(
            "if ({kind} === 1) {{ {k} = {c} = {c} + 1; {v} = {s}[{k}]; if ({v} === undefined) break; }}\n\
             else if ({kind} === 2) {{ if ({at} >= {keys}.length) break; {k} = {keys}[{at}++]; {v} = $pv({s}, {k}); if ({v} === undefined) continue; }}\n\
             else {{ {k} = {next}; if ({k} === undefined) {{ $n = 1; break; }} {extra} $n = 1; {c} = {k}; }}\n",
            v = names.get(1).cloned().unwrap_or_else(|| "$v".into()),
            extra = names[1..]
                .iter()
                .enumerate()
                .map(|(i, name)| format!("{name} = $n === 1 ? undefined : $r[{}];", i + 1))
                .collect::<String>(),
        ));
        if names.len() < KEY_AND_VALUE {
            step = step.replacen("let ", "let $v, ", 1);
        }
        step
    }
}
