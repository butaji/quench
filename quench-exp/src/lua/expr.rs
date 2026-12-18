//! The Lua 5.4 parser, expressions: precedence climbing over Lua's priority table, suffix chains
//! (fields, indexing, calls, method calls), table constructors and function bodies.

use super::lex::Tok;
use super::parse::{Parser, R};
use crate::block::{Head, Ref};

/// Lua's `UNARY_PRIORITY`: binds tighter than every binary operator but `^`.
const UNARY_PRIORITY: u8 = 12;
/// The priority below every operator: a whole expression.
const ANY_PRIORITY: u8 = 0;
/// A method's implicit first parameter.
const SELF: &[u8] = b"self";

/// A binary operator: its left and right priorities (right below left is right-associative) and
/// its node's head.
#[rustfmt::skip]
fn binary(t: Tok) -> Option<(u8, u8, Head)> {
    use Tok::*;
    Some(match t {
        Or => (1, 1, Head::Or),
        And => (2, 2, Head::And),
        Lt => (3, 3, Head::Lt), Gt => (3, 3, Head::Gt), Le => (3, 3, Head::Le), Ge => (3, 3, Head::Ge),
        Ne => (3, 3, Head::Ne), Eq => (3, 3, Head::Eq),
        Pipe => (4, 4, Head::BOr),
        Tilde => (5, 5, Head::BXor),
        Amp => (6, 6, Head::BAnd),
        Shl => (7, 7, Head::Shl), Shr => (7, 7, Head::Shr),
        Concat => (9, 8, Head::Concat),
        Plus => (10, 10, Head::Add), Minus => (10, 10, Head::Sub),
        Star => (11, 11, Head::Mul), Slash => (11, 11, Head::Div), DSlash => (11, 11, Head::IDiv), Percent => (11, 11, Head::Mod),
        Caret => (14, 13, Head::Pow),
        _ => return None,
    })
}

fn unary(t: Tok) -> Option<Head> {
    Some(match t {
        Tok::Minus => Head::Neg,
        Tok::Not => Head::Not,
        Tok::Hash => Head::Len,
        Tok::Tilde => Head::BNot,
        _ => return None,
    })
}

impl Parser<'_> {
    pub fn expr(&mut self) -> R<Ref> {
        self.subexpr(ANY_PRIORITY)
    }

    pub fn expr_list(&mut self) -> R<Ref> {
        let base = self.open(self.line());
        loop {
            let e = self.expr()?;
            self.push(e);
            if !self.test(Tok::Comma)? {
                return Ok(self.close(Head::List, base));
            }
        }
    }

    /// Operators binding tighter than `limit`, folded left to right.
    fn subexpr(&mut self, limit: u8) -> R<Ref> {
        self.enter()?;
        let mut e = match unary(self.tok()) {
            Some(head) => {
                let line = self.line();
                self.next()?;
                let operand = self.subexpr(UNARY_PRIORITY)?;
                self.node(head, line, &[operand])
            }
            None => self.simple()?,
        };
        while let Some((left, right, head)) = binary(self.tok()) {
            if left <= limit {
                break;
            }
            let line = self.line();
            self.next()?;
            let r = self.subexpr(right)?;
            e = self.node(head, line, &[e, r]);
        }
        self.leave();
        Ok(e)
    }

    /// A literal's head and value (`Ref::NONE` when it has none).
    fn literal(&mut self) -> Option<(Head, Ref)> {
        Some(match self.tok() {
            Tok::Int => (Head::Int, self.b.int(self.lx.int)),
            Tok::Float => (Head::Float, self.b.float(self.lx.float)),
            Tok::Str => (Head::Str, self.b.str(&self.lx.buf)),
            Tok::Nil => (Head::Nil, Ref::NONE),
            Tok::True => (Head::True, Ref::NONE),
            Tok::False => (Head::False, Ref::NONE),
            Tok::Dots if self.vararg => (Head::Vararg, Ref::NONE),
            _ => return None,
        })
    }

    fn simple(&mut self) -> R<Ref> {
        let line = self.line();
        let Some((head, value)) = self.literal() else {
            return match self.tok() {
                Tok::Dots => self.error("cannot use '...' outside a vararg function"),
                Tok::LBrace => self.table(),
                Tok::Function => {
                    self.next()?;
                    let anonymous = self.b.str(b"");
                    self.body(false, line, anonymous)
                }
                _ => self.suffixed(),
            };
        };
        self.next()?;
        let kids: &[Ref] = if value == Ref::NONE { &[] } else { &[value] };
        Ok(self.node(head, line, kids))
    }

    fn primary(&mut self) -> R<Ref> {
        let line = self.line();
        match self.tok() {
            Tok::Name => {
                let name = self.name()?;
                Ok(self.node(Head::Name, line, &[name]))
            }
            Tok::LParen => {
                self.next()?;
                let e = self.expr()?;
                self.check_match(Tok::RParen, Tok::LParen, line)?;
                Ok(self.node(Head::Paren, line, &[e]))
            }
            _ => self.error("unexpected symbol"),
        }
    }

    /// A primary expression and its suffixes; every call in the chain takes the chain's line.
    pub fn suffixed(&mut self) -> R<Ref> {
        let line = self.line();
        let mut e = self.primary()?;
        loop {
            e = match self.tok() {
                Tok::Dot => {
                    self.next()?;
                    let key = self.name_str()?;
                    self.node(Head::Index, line, &[e, key])
                }
                Tok::LBracket => {
                    self.next()?;
                    let key = self.expr()?;
                    self.expect(Tok::RBracket)?;
                    self.node(Head::Index, line, &[e, key])
                }
                Tok::Colon => {
                    self.next()?;
                    let name = self.name()?;
                    let args = self.call_args(line)?;
                    self.node(Head::Method, line, &[e, name, args])
                }
                Tok::LParen | Tok::Str | Tok::LBrace => {
                    let args = self.call_args(line)?;
                    self.node(Head::Call, line, &[e, args])
                }
                _ => return Ok(e),
            };
        }
    }

    /// A name read as a string constant: a field key.
    fn name_str(&mut self) -> R<Ref> {
        let line = self.line();
        let name = self.name()?;
        Ok(self.node(Head::Str, line, &[name]))
    }

    fn call_args(&mut self, line: u32) -> R<Ref> {
        let args = match self.tok() {
            Tok::LParen => {
                self.next()?;
                if self.tok() == Tok::RParen { self.node(Head::List, line, &[]) } else { self.expr_list()? }
            }
            Tok::LBrace | Tok::Str => {
                let arg = self.simple()?;
                return Ok(self.node(Head::List, line, &[arg]));
            }
            _ => return self.error("function arguments expected"),
        };
        self.check_match(Tok::RParen, Tok::LParen, line)?;
        Ok(args)
    }

    /// `{ items and fields }`: positional items and keyed fields go to separate lists.
    fn table(&mut self) -> R<Ref> {
        let line = self.line();
        self.next()?;
        let (base, fields_base) = (self.open(line), self.fields.len());
        while self.tok() != Tok::RBrace {
            match self.field()? {
                Ok(field) => self.fields.push(field),
                Err(item) => self.push(item),
            }
            if !self.test(Tok::Comma)? && !self.test(Tok::Semi)? {
                break;
            }
        }
        self.check_match(Tok::RBrace, Tok::LBrace, line)?;
        let items = self.close(Head::List, base);
        let base = self.open(line);
        (fields_base..self.fields.len()).for_each(|i| self.b.push(self.fields[i]));
        self.fields.truncate(fields_base);
        let fields = self.close(Head::List, base);
        Ok(self.node(Head::Table, line, &[items, fields]))
    }

    /// One constructor entry: `Ok` a keyed field, `Err` a positional item.
    fn field(&mut self) -> R<Result<Ref, Ref>> {
        let line = self.line();
        let key = match self.tok() {
            Tok::Name if self.peek_is(Tok::Assign)? => self.name_str()?,
            Tok::LBracket => {
                self.next()?;
                let k = self.expr()?;
                self.expect(Tok::RBracket)?;
                k
            }
            _ => return Ok(Err(self.expr()?)),
        };
        self.expect(Tok::Assign)?;
        let value = self.expr()?;
        Ok(Ok(self.node(Head::Field, line, &[key, value])))
    }

    /// `(params) block end` after `function`; a method takes `self` first. `name` is the
    /// function's name as written (empty for an anonymous one).
    pub fn body(&mut self, method: bool, line: u32, name: Ref) -> R<Ref> {
        self.expect(Tok::LParen)?;
        let base = self.open(line);
        if method {
            let s = self.b.str(SELF);
            self.push(s);
        }
        let vararg = self.tok() != Tok::RParen && self.params()?;
        let params = self.close(Head::Names, base);
        self.expect(Tok::RParen)?;
        let outer = std::mem::replace(&mut self.vararg, vararg);
        let block = self.block()?;
        self.vararg = outer;
        self.check_match(Tok::End, Tok::Function, line)?;
        Ok(self.node(Head::Func, line, &[params, Ref::bool(vararg), block, name]))
    }

    /// A non-empty parameter list onto the build stack; whether it ends with `...`.
    fn params(&mut self) -> R<bool> {
        loop {
            if self.test(Tok::Dots)? {
                return Ok(true);
            }
            if self.tok() != Tok::Name {
                return self.error("<name> or '...' expected");
            }
            let name = self.name()?;
            self.push(name);
            if !self.test(Tok::Comma)? {
                return Ok(false);
            }
        }
    }
}
