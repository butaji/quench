//! Expressions. A numeric fact (`Facts::is_numeric`) lowers an operator to the bare JS
//! operator; otherwise the operator runs on numbers inline and defers to the library's
//! slow path (`$arith`, `$lt`, `$le`, `$eq`, `$cat`) for coercions and metamethods.

use super::{local_name, number_literal, property, string_literal, Emitter, Ty};
use crate::ast::{BinOp, Expr, Field, UnOp};
use crate::Error;

/// Arithmetic operators: Lua operator, JS operator, metamethod event.
const ARITH: [(BinOp, &str, &str); 5] = [
    (BinOp::Add, "+", "add"),
    (BinOp::Sub, "-", "sub"),
    (BinOp::Mul, "*", "mul"),
    (BinOp::Div, "/", "div"),
    (BinOp::Pow, "**", "pow"),
];

/// Bitwise operators on 32-bit integers, as LuaJIT's `bit` library computes them.
const BITWISE: [(BinOp, &str); 5] = [
    (BinOp::BAnd, "&"),
    (BinOp::BOr, "|"),
    (BinOp::BXor, "^"),
    (BinOp::Shl, "<<"),
    (BinOp::Shr, ">>>"),
];

/// A store target whose object and key are already evaluated.
pub(super) enum Place {
    Local(String),
    Global(String),
    Field(String, String),
    Dynamic(String, String),
}

/// A value with no operands: a literal, a vararg or a variable.
fn leaf(expr: &Expr) -> String {
    match expr {
        Expr::Nil => "undefined".into(),
        Expr::True => "true".into(),
        Expr::False => "false".into(),
        Expr::Num(n) => number_literal(*n),
        Expr::Str(bytes) => string_literal(bytes),
        Expr::Vararg => "$va[0]".into(),
        Expr::Local(var) => local_name(var),
        Expr::Global(name) => format!("$G{}", property(name.as_bytes())),
        _ => unreachable!("leaves are the expressions without operands"),
    }
}

/// The multi-value last positional field of a table constructor, which spreads into it.
fn multi_tail(fields: &[Field]) -> Option<&Expr> {
    match fields.last() {
        Some(Field::Positional(value)) if value.is_multi() => Some(value),
        _ => None,
    }
}

impl Emitter<'_> {
    /// An operand that may be evaluated twice: no effects, no cost.
    fn reusable(expr: &Expr) -> bool {
        matches!(expr, Expr::Local(_) | Expr::Num(_) | Expr::Str(_) | Expr::Nil | Expr::True | Expr::False)
    }

    /// `expr`'s value bound for reuse: either its own text or `(temp = value)` and `temp`.
    fn bind(&mut self, expr: &Expr) -> Result<(String, String), Error> {
        let value = self.expr(expr)?;
        if Self::reusable(expr) {
            return Ok((value.clone(), value));
        }
        let temp = self.temp();
        Ok((format!("({temp} = {value})"), temp))
    }

    /// The single value of `expr`.
    pub(super) fn expr(&mut self, expr: &Expr) -> Result<String, Error> {
        Ok(match expr {
            Expr::Function(function) => format!("({})", self.function(function)?),
            Expr::Name(name) => return Err(Error::new(0, &format!("unresolved name {name}"))),
            Expr::Paren(inner) => self.expr(inner)?,
            Expr::Index(object, key) => self.index(object, key)?,
            Expr::Call(..) | Expr::Method(..) => self.call_single(expr)?,
            Expr::Binary(op, left, right) => self.binary(*op, left, right)?,
            Expr::Unary(op, operand) => self.unary(*op, operand)?,
            Expr::Table(fields) => self.table(fields, None)?,
            _ => leaf(expr),
        })
    }

    /// `expr` as a JS boolean under Lua truthiness: only nil and false are false.
    pub(super) fn cond(&mut self, expr: &Expr) -> Result<String, Error> {
        Ok(match expr {
            Expr::Binary(BinOp::And, l, r) => format!("({} && {})", self.cond(l)?, self.cond(r)?),
            Expr::Binary(BinOp::Or, l, r) => format!("({} || {})", self.cond(l)?, self.cond(r)?),
            Expr::Unary(UnOp::Not, operand) => format!("!{}", self.cond(operand)?),
            Expr::Paren(inner) => self.cond(inner)?,
            Expr::Nil | Expr::False => "false".into(),
            _ => match self.ty(expr) {
                Ty::Bool => self.expr(expr)?,
                Ty::Num | Ty::Str => format!("({}, true)", self.expr(expr)?),
                Ty::Nil => format!("({}, false)", self.expr(expr)?),
                Ty::Any => {
                    let (first, again) = self.bind(expr)?;
                    format!("({first} !== undefined && {again} !== false)")
                }
            },
        })
    }

    fn index(&mut self, object: &Expr, key: &Expr) -> Result<String, Error> {
        let object = self.expr(object)?;
        match key {
            Expr::Str(bytes) => Ok(format!("{object}{}", property(bytes))),
            _ if self.ty(key) == Ty::Num => Ok(format!("{object}[{}]", self.expr(key)?)),
            _ => {
                let o = self.temp();
                let (k_first, k) = self.bind(key)?;
                Ok(format!("({o} = {object}, $keyed({k_first}) ? {o}[{k}] : $hget({o}, {k}))"))
            }
        }
    }

    /// Evaluate a store target's object and key into temporaries (for multiple assignment).
    pub(super) fn place(&mut self, target: &Expr, out: &mut String) -> Result<Place, Error> {
        Ok(match target {
            Expr::Local(var) => Place::Local(local_name(var)),
            Expr::Global(name) => Place::Global(name.clone()),
            Expr::Index(object, key) => {
                let o = self.temp();
                out.push_str(&format!("{o} = {};\n", self.expr(object)?));
                match &**key {
                    Expr::Str(bytes) => Place::Field(o, property(bytes)),
                    _ => {
                        let k = self.temp();
                        out.push_str(&format!("{k} = {};\n", self.expr(key)?));
                        let numeric = self.ty(key) == Ty::Num;
                        if numeric { Place::Field(o, format!("[{k}]")) } else { Place::Dynamic(o, k) }
                    }
                }
            }
            _ => return Err(Error::new(0, "cannot assign")),
        })
    }

    pub(super) fn store_place(&mut self, place: Place, value: String) -> Result<String, Error> {
        Ok(match place {
            Place::Local(name) => format!("{name} = {value}"),
            Place::Global(name) => format!("$G{} = {value}", property(name.as_bytes())),
            Place::Field(object, suffix) => format!("{object}{suffix} = {value}"),
            Place::Dynamic(object, key) => {
                format!("($keyed({key}) ? {object}[{key}] = {value} : $hset({object}, {key}, {value}))")
            }
        })
    }

    /// A single assignment `target = value`, operands in Lua's order.
    pub(super) fn store(&mut self, target: &Expr, value: String) -> Result<String, Error> {
        match target {
            Expr::Index(object, key) if !matches!(&**key, Expr::Str(_)) && self.ty(key) != Ty::Num => {
                let o = self.temp();
                let k = self.temp();
                let v = self.temp();
                let object = self.expr(object)?;
                let key = self.expr(key)?;
                Ok(format!(
                    "{o} = {object}, {k} = {key}, {v} = {value}, $keyed({k}) ? {o}[{k}] = {v} : $hset({o}, {k}, {v})"
                ))
            }
            Expr::Index(object, key) => {
                let object = self.expr(object)?;
                let suffix = match &**key {
                    Expr::Str(bytes) => property(bytes),
                    _ => format!("[{}]", self.expr(key)?),
                };
                Ok(format!("{object}{suffix} = {value}"))
            }
            Expr::Local(var) => Ok(format!("{} = {value}", local_name(var))),
            Expr::Global(name) => Ok(format!("$G{} = {value}", property(name.as_bytes()))),
            _ => Err(Error::new(0, "cannot assign")),
        }
    }

    fn binary(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Result<String, Error> {
        if let Some(&(_, js, event)) = ARITH.iter().find(|row| row.0 == op) {
            return self.arith(js, event, left, right);
        }
        if let Some(&(_, js)) = BITWISE.iter().find(|row| row.0 == op) {
            return Ok(format!("({} {js} {})", self.expr(left)?, self.expr(right)?));
        }
        match op {
            BinOp::Mod => self.modulo(left, right),
            BinOp::IDiv => Ok(format!("Math.floor({})", self.arith("/", "div", left, right)?)),
            BinOp::Concat => self.concat(left, right),
            BinOp::And | BinOp::Or => self.logical(op, left, right),
            _ => self.comparison(op, left, right),
        }
    }

    fn comparison(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Result<String, Error> {
        match op {
            BinOp::Eq | BinOp::Ne => self.equality(op == BinOp::Ne, left, right),
            BinOp::Lt => self.order("<", "$lt", false, left, right),
            BinOp::Le => self.order("<=", "$le", false, left, right),
            BinOp::Gt => self.order(">", "$lt", true, left, right),
            BinOp::Ge => self.order(">=", "$le", true, left, right),
            _ => unreachable!("every operator has a row"),
        }
    }

    /// A guard that both operands are numbers, omitting operands known numeric.
    fn numeric_guard(&self, left: (&Expr, &str), right: (&Expr, &str)) -> String {
        let checks: Vec<String> = [left, right]
            .into_iter()
            .filter(|(expr, _)| self.ty(expr) != Ty::Num)
            .map(|(_, text)| format!("typeof {text} === \"number\""))
            .collect();
        checks.join(" && ")
    }

    fn arith(&mut self, js: &str, event: &str, left: &Expr, right: &Expr) -> Result<String, Error> {
        if self.ty(left) == Ty::Num && self.ty(right) == Ty::Num {
            return Ok(format!("({} {js} {})", self.expr(left)?, self.expr(right)?));
        }
        let (l_first, l) = self.bind(left)?;
        let (r_first, r) = self.bind(right)?;
        let guard = self.numeric_guard((left, &l), (right, &r));
        Ok(format!(
            "({l_first}, {r_first}, {guard} ? {l} {js} {r} : $arith(\"{event}\", {l}, {r}))"
        ))
    }

    /// Lua 5.1 `luai_nummod`: `a - floor(a/b)*b`, so the result takes the divisor's sign.
    fn modulo(&mut self, left: &Expr, right: &Expr) -> Result<String, Error> {
        let (l_first, l) = self.bind(left)?;
        let (r_first, r) = self.bind(right)?;
        if self.ty(left) == Ty::Num && self.ty(right) == Ty::Num {
            return Ok(format!("({l_first}, {r_first}, {l} - Math.floor({l} / {r}) * {r})"));
        }
        let guard = self.numeric_guard((left, &l), (right, &r));
        Ok(format!(
            "({l_first}, {r_first}, {guard} ? {l} - Math.floor({l} / {r}) * {r} : $arith(\"mod\", {l}, {r}))"
        ))
    }

    fn concat(&mut self, left: &Expr, right: &Expr) -> Result<String, Error> {
        let (l_first, l) = self.bind(left)?;
        let (r_first, r) = self.bind(right)?;
        let checks: Vec<String> = [(left, &l), (right, &r)]
            .into_iter()
            .filter(|(expr, _)| self.ty(expr) != Ty::Str)
            .map(|(_, text)| format!("typeof {text} === \"string\""))
            .collect();
        if checks.is_empty() {
            return Ok(format!("({l_first} + {r_first})"));
        }
        Ok(format!("({l_first}, {r_first}, {} ? {l} + {r} : $cat({l}, {r}))", checks.join(" && ")))
    }

    fn logical(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Result<String, Error> {
        if self.ty(left) == Ty::Bool && self.ty(right) == Ty::Bool {
            let js = if op == BinOp::And { "&&" } else { "||" };
            return Ok(format!("({} {js} {})", self.expr(left)?, self.expr(right)?));
        }
        let (first, again) = self.bind(left)?;
        let right = self.expr(right)?;
        let truthy = format!("({first} !== undefined && {again} !== false)");
        Ok(match op {
            BinOp::And => format!("({truthy} ? {right} : {again})"),
            _ => format!("({truthy} ? {again} : {right})"),
        })
    }

    fn equality(&mut self, negate: bool, left: &Expr, right: &Expr) -> Result<String, Error> {
        let (js, prefix) = if negate { ("!==", "!") } else { ("===", "") };
        let plain = [left, right].iter().any(|e| matches!(self.ty(e), Ty::Num | Ty::Str | Ty::Bool | Ty::Nil));
        if plain {
            return Ok(format!("({} {js} {})", self.expr(left)?, self.expr(right)?));
        }
        let (l_first, l) = self.bind(left)?;
        let (r_first, r) = self.bind(right)?;
        Ok(format!(
            "{prefix}({l_first}, {r_first}, {l} === {r} || (typeof {l} === \"object\" && typeof {r} === \"object\" && $eq({l}, {r})))"
        ))
    }

    /// `<`, `<=`, and their mirrors; `swap` evaluates left first but tests `right op left`.
    fn order(&mut self, js: &str, slow: &str, swap: bool, left: &Expr, right: &Expr) -> Result<String, Error> {
        if self.ty(left) == Ty::Num && self.ty(right) == Ty::Num {
            return Ok(format!("({} {js} {})", self.expr(left)?, self.expr(right)?));
        }
        let (l_first, l) = self.bind(left)?;
        let (r_first, r) = self.bind(right)?;
        let guard = self.numeric_guard((left, &l), (right, &r));
        let (a, b) = if swap { (&r, &l) } else { (&l, &r) };
        Ok(format!("({l_first}, {r_first}, {guard} ? {l} {js} {r} : {slow}({a}, {b}))"))
    }

    fn unary(&mut self, op: UnOp, operand: &Expr) -> Result<String, Error> {
        Ok(match op {
            UnOp::Not => format!("!{}", self.cond(operand)?),
            UnOp::BNot => format!("(~{})", self.expr(operand)?),
            UnOp::Len => match operand {
                Expr::Str(bytes) => bytes.len().to_string(),
                _ => format!("$len({})", self.expr(operand)?),
            },
            UnOp::Neg if self.ty(operand) == Ty::Num => format!("(-{})", self.expr(operand)?),
            UnOp::Neg => {
                let (first, again) = self.bind(operand)?;
                format!("({first}, typeof {again} === \"number\" ? -{again} : $arith(\"unm\", {again}, {again}))")
            }
        })
    }

    /// A table constructor: an object literal when every key is static, else assignments in
    /// field order; a multi-value last positional field spreads into the array part.
    /// `meta`, when given, is a reusable metatable expression the table is created with
    /// (`setmetatable({...}, mt)`): its prototype and metatable are set in the literal.
    pub(super) fn table(&mut self, fields: &[Field], meta: Option<&str>) -> Result<String, Error> {
        let static_keys = fields.iter().all(|field| match field {
            Field::Positional(_) => true,
            Field::Named(key, _) => matches!(key, Expr::Str(_)) || self.ty(key) == Ty::Num && matches!(key, Expr::Num(_)),
        });
        let tail = multi_tail(fields);
        let body_fields = &fields[..fields.len() - usize::from(tail.is_some())];
        let mut position = 0u32;
        if meta.is_some() && (!static_keys || tail.is_some()) {
            return Err(Error::new(0, "a metatable literal needs static keys"));
        }
        let object = if static_keys {
            self.literal_object(meta, body_fields, &mut position)?
        } else {
            self.assigned_table(body_fields, &mut position)?
        };
        match tail {
            None => Ok(object),
            Some(value) => self.spread_tail(object, position, value),
        }
    }

    /// An object literal of static keys, created with `meta` as its metatable when given.
    fn literal_object(&mut self, meta: Option<&str>, fields: &[Field], position: &mut u32) -> Result<String, Error> {
        let mut parts = match meta {
            Some(mt) => vec![format!("__proto__: $proto({mt})"), format!("[$M]: {mt}")],
            None => vec!["__proto__: null".to_owned()],
        };
        for field in fields {
            parts.push(self.literal_field(field, position)?);
        }
        Ok(format!("{{{}}}", parts.join(", ")))
    }

    fn literal_field(&mut self, field: &Field, position: &mut u32) -> Result<String, Error> {
        Ok(match field {
            Field::Positional(value) => {
                *position += 1;
                format!("{position}: {}", self.expr(value)?)
            }
            Field::Named(Expr::Str(bytes), value) => {
                format!("[{}]: {}", string_literal(bytes), self.expr(value)?)
            }
            Field::Named(key, value) => format!("[{}]: {}", self.expr(key)?, self.expr(value)?),
        })
    }

    fn assigned_table(&mut self, fields: &[Field], position: &mut u32) -> Result<String, Error> {
        let t = self.temp();
        let mut parts = vec![format!("{t} = {{__proto__: null}}")];
        for field in fields {
            match field {
                Field::Positional(value) => {
                    *position += 1;
                    parts.push(format!("{t}[{position}] = {}", self.expr(value)?));
                }
                Field::Named(key, value) => {
                    let k = self.temp();
                    let key = self.expr(key)?;
                    let value = self.expr(value)?;
                    parts.push(format!("{k} = {key}, $keyed({k}) ? {t}[{k}] = {value} : $hset({t}, {k}, {value})"));
                }
            }
        }
        parts.push(t);
        Ok(format!("({})", parts.join(", ")))
    }
}
