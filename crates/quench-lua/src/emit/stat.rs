//! Statements.

use super::{local_name, Emitter, Ty};
use crate::ast::{Block, Expr, Stat, Var};
use crate::Error;

impl Emitter<'_> {
    pub(super) fn stat(&mut self, stat: &Stat) -> Result<String, Error> {
        Ok(match stat {
            Stat::Expr(expr) => self.call_statement(expr)?,
            Stat::Local(vars, exprs) => self.local(vars, exprs)?,
            Stat::LocalFunction(var, function) => {
                format!("let {} = {};\n", local_name(var), self.function(function)?)
            }
            Stat::Assign(targets, exprs) => self.assign(targets, exprs)?,
            Stat::Break => "break;\n".into(),
            Stat::Goto(name) => self.goto(name)?,
            Stat::Label(_) => String::new(),
            _ => self.compound(stat)?,
        })
    }

    /// A statement that holds a block: `do`, a loop, or a conditional.
    fn compound(&mut self, stat: &Stat) -> Result<String, Error> {
        Ok(match stat {
            Stat::Do(body) => format!("{{\n{}}}\n", self.block(body)?),
            Stat::While(cond, body) => {
                format!("while ({}) {{\n{}}}\n", self.cond(cond)?, self.block(body)?)
            }
            Stat::Repeat(body, cond) => self.repeat(body, cond)?,
            Stat::If(arms, otherwise) => self.if_stat(arms, otherwise.as_ref())?,
            Stat::NumericFor(var, start, limit, step, body) => {
                self.numeric_for(var, start, limit, step.as_ref(), body)?
            }
            Stat::GenericFor(vars, exprs, body, line) => self.generic_for(vars, exprs, body, *line)?,
            _ => unreachable!("every simple statement is lowered by `stat`"),
        })
    }

    fn goto(&self, name: &str) -> Result<String, Error> {
        match self.labels.iter().rev().find(|(lua, _)| lua == name) {
            Some((_, label)) => Ok(format!("break {label};\n")),
            None => Err(Error::new(0, &format!("goto {name}: only jumps to the end of an enclosing block are supported"))),
        }
    }

    /// `local a, b = e1, e2`: values in order, the last expression adjusted to fill.
    fn local(&mut self, vars: &[Var], exprs: &[Expr]) -> Result<String, Error> {
        let names: Vec<String> = vars.iter().map(local_name).collect();
        let (values, extra) = self.adjusted(exprs, vars.len())?;
        let mut out = String::new();
        let decls: Vec<String> = names
            .iter()
            .zip(values.iter().map(Some).chain(std::iter::repeat(None)))
            .map(|(name, value)| match value {
                Some(value) => format!("{name} = {value}"),
                None => name.clone(),
            })
            .collect();
        out.push_str(&format!("let {};\n", decls.join(", ")));
        out.push_str(&extra.fill(&names[values.len().min(names.len())..]));
        Ok(out)
    }

    fn assign(&mut self, targets: &[Expr], exprs: &[Expr]) -> Result<String, Error> {
        if let ([target], [expr]) = (targets, exprs) {
            return Ok(format!("{};\n", self.store(target, expr)?));
        }
        // Lua evaluates every operand before assigning: targets' objects and keys, then values.
        let mut out = String::new();
        let mut places = Vec::new();
        for target in targets {
            places.push(self.place(target, &mut out)?);
        }
        let (values, extra) = self.adjusted(exprs, targets.len())?;
        let mut temps = Vec::new();
        for value in values {
            let temp = self.temp();
            out.push_str(&format!("{temp} = {value};\n"));
            temps.push(temp);
        }
        let rest: Vec<String> = (temps.len()..targets.len()).map(|_| self.temp()).collect();
        out.push_str(&extra.fill(&rest));
        // A target past the expressions takes nil, unless a multi-value expression fills it.
        let past_nil = !exprs.last().is_some_and(Expr::is_multi);
        for (i, (place, value)) in places.into_iter().zip(temps.into_iter().chain(rest)).enumerate() {
            let nil = exprs.get(i).map_or(past_nil, |e| self.ty(e) == Ty::Nil);
            out.push_str(&format!("{};\n", self.store_place(place, value, nil)));
        }
        Ok(out)
    }

    fn repeat(&mut self, body: &Block, cond: &Expr) -> Result<String, Error> {
        // The condition sees the body's locals, so it is tested inside the body's scope.
        let mut inner = self.block(body)?;
        inner.push_str(&format!("if ({}) break;\n", self.cond(cond)?));
        Ok(format!("for (;;) {{\n{inner}}}\n"))
    }

    fn if_stat(&mut self, arms: &[(Expr, Block)], otherwise: Option<&Block>) -> Result<String, Error> {
        let mut out = String::new();
        for (index, (cond, body)) in arms.iter().enumerate() {
            let keyword = if index == 0 { "if" } else { " else if" };
            out.push_str(&format!("{keyword} ({}) {{\n{}}}", self.cond(cond)?, self.block(body)?));
        }
        if let Some(body) = otherwise {
            out.push_str(&format!(" else {{\n{}}}", self.block(body)?));
        }
        out.push('\n');
        Ok(out)
    }

    fn numeric_for(
        &mut self,
        var: &Var,
        start: &Expr,
        limit: &Expr,
        step: Option<&Expr>,
        body: &Block,
    ) -> Result<String, Error> {
        let name = local_name(var);
        let start = self.for_number(start, "initial")?;
        let limit_temp = self.temp();
        let limit = format!("{limit_temp} = {}", self.for_number(limit, "limit")?);
        let counter = if self.facts.is_reassigned(var) { self.temp() } else { name.clone() };
        let (step_init, test, advance) = self.counting(step, &counter, &limit_temp)?;
        let head = format!("for (let {counter} = {start}, {step_init}{limit}; {test}; {advance})");
        let mut inner = String::new();
        if counter != name {
            inner.push_str(&format!("let {name} = {counter};\n"));
        }
        inner.push_str(&self.block(body)?);
        // A declared temporary cannot be redeclared by `let`; loop heads use fresh names.
        Ok(format!("{head}{{\n{inner}}}\n"))
    }

    /// A numeric `for`'s step clauses: the initializer, the continuation test, and the advance.
    /// A literal step is known in sign and value; any other step is a temporary, read once.
    fn counting(&mut self, step: Option<&Expr>, counter: &str, limit: &str) -> Result<(String, String, String), Error> {
        match step {
            None => Ok((String::new(), format!("{counter} <= {limit}"), format!("{counter}++"))),
            Some(Expr::Num(n)) => {
                let cmp = if *n >= 0.0 { "<=" } else { ">=" };
                let lit = super::number_literal(*n);
                Ok((String::new(), format!("{counter} {cmp} {limit}"), format!("{counter} += {lit}")))
            }
            Some(step) => {
                let s = self.temp();
                let init = format!("{s} = {}, ", self.for_number(step, "step")?);
                let test = format!("({s} > 0 ? {counter} <= {limit} : {counter} >= {limit})");
                Ok((init, test, format!("{counter} += {s}")))
            }
        }
    }

    /// A numeric `for` control value: a number as it is, else coerced (§2.4.5, `forprep`).
    fn for_number(&mut self, expr: &Expr, what: &str) -> Result<String, Error> {
        let value = self.expr(expr)?;
        Ok(if self.ty(expr) == super::Ty::Num { value } else { format!("$fornum({value}, \"{what}\")") })
    }
}
