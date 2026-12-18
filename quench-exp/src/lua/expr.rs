//! The Lua 5.4 parser, expressions: precedence climbing over Lua's priority table, suffix chains
//! (fields, indexing, calls, method calls), table constructors and function bodies.

use super::lex::Tok;
use super::parse::{Parser, R, node};
use crate::tree::Tree;

/// Lua's `UNARY_PRIORITY`: binds tighter than every binary operator but `^`.
const UNARY_PRIORITY: u8 = 12;
/// The priority below every operator: a whole expression.
const ANY_PRIORITY: u8 = 0;

/// A binary operator: its left and right priorities (right below left is right-associative) and
/// its name in the tree.
#[rustfmt::skip]
fn binary(t: Tok) -> Option<(u8, u8, &'static str)> {
    use Tok::*;
    Some(match t {
        Or => (1, 1, "or"),
        And => (2, 2, "and"),
        Lt => (3, 3, "<"), Gt => (3, 3, ">"), Le => (3, 3, "<="), Ge => (3, 3, ">="),
        Ne => (3, 3, "~="), Eq => (3, 3, "=="),
        Pipe => (4, 4, "|"),
        Tilde => (5, 5, "~"),
        Amp => (6, 6, "&"),
        Shl => (7, 7, "<<"), Shr => (7, 7, ">>"),
        Concat => (9, 8, ".."),
        Plus => (10, 10, "+"), Minus => (10, 10, "-"),
        Star => (11, 11, "*"), Slash => (11, 11, "/"), DSlash => (11, 11, "//"), Percent => (11, 11, "%"),
        Caret => (14, 13, "^"),
        _ => return None,
    })
}

fn unary(t: Tok) -> Option<&'static str> {
    Some(match t {
        Tok::Minus => "-",
        Tok::Not => "not",
        Tok::Hash => "#",
        Tok::Tilde => "~",
        _ => return None,
    })
}

fn op(name: &'static str) -> Tree {
    Tree::Str(name.as_bytes().to_vec())
}

impl Parser<'_> {
    pub fn expr(&mut self) -> R<Tree> {
        self.subexpr(ANY_PRIORITY)
    }

    pub fn expr_list(&mut self) -> R<Tree> {
        let line = self.line();
        let base = self.stack.len();
        loop {
            let e = self.expr()?;
            self.stack.push(e);
            if !self.test(Tok::Comma)? {
                return Ok(node("list", line, self.list_from(base)));
            }
        }
    }

    /// Operators binding tighter than `limit`, folded left to right.
    fn subexpr(&mut self, limit: u8) -> R<Tree> {
        self.enter()?;
        let mut e = match unary(self.tok()) {
            Some(name) => {
                let line = self.line();
                self.next()?;
                node("unop", line, vec![op(name), self.subexpr(UNARY_PRIORITY)?])
            }
            None => self.simple()?,
        };
        while let Some((left, right, name)) = binary(self.tok()) {
            if left <= limit {
                break;
            }
            let line = self.line();
            self.next()?;
            let r = self.subexpr(right)?;
            e = match name {
                "and" | "or" => node(name, line, vec![e, r]),
                _ => node("binop", line, vec![op(name), e, r]),
            };
        }
        self.leave();
        Ok(e)
    }

    fn simple(&mut self) -> R<Tree> {
        let line = self.line();
        let (tag, kids) = match self.tok() {
            Tok::Int => ("int", vec![Tree::Int(self.lx.int)]),
            Tok::Float => ("float", vec![Tree::Float(self.lx.float)]),
            Tok::Str => ("str", vec![Tree::Str(self.lx.buf.clone())]),
            Tok::Nil => ("nil", Vec::new()),
            Tok::True => ("true", Vec::new()),
            Tok::False => ("false", Vec::new()),
            Tok::Dots if !self.vararg => {
                return self.error("cannot use '...' outside a vararg function");
            }
            Tok::Dots => ("vararg", Vec::new()),
            Tok::LBrace => return self.table(),
            Tok::Function => {
                self.next()?;
                return self.body(false, line, Vec::new());
            }
            _ => return self.suffixed(),
        };
        self.next()?;
        Ok(node(tag, line, kids))
    }

    fn primary(&mut self) -> R<Tree> {
        let line = self.line();
        match self.tok() {
            Tok::Name => Ok(node("name", line, vec![Tree::Str(self.name()?)])),
            Tok::LParen => {
                self.next()?;
                let e = self.expr()?;
                self.check_match(Tok::RParen, Tok::LParen, line)?;
                Ok(node("paren", line, vec![e]))
            }
            _ => self.error("unexpected symbol"),
        }
    }

    /// A primary expression and its suffixes; every call in the chain takes the chain's line.
    pub fn suffixed(&mut self) -> R<Tree> {
        let line = self.line();
        let mut e = self.primary()?;
        loop {
            e = match self.tok() {
                Tok::Dot => {
                    self.next()?;
                    let key = self.name_str()?;
                    node("index", line, vec![e, key])
                }
                Tok::LBracket => {
                    self.next()?;
                    let key = self.expr()?;
                    self.expect(Tok::RBracket)?;
                    node("index", line, vec![e, key])
                }
                Tok::Colon => {
                    self.next()?;
                    let name = self.name()?;
                    let args = self.call_args(line)?;
                    node("method", line, vec![e, Tree::Str(name), args])
                }
                Tok::LParen | Tok::Str | Tok::LBrace => {
                    let args = self.call_args(line)?;
                    node("call", line, vec![e, args])
                }
                _ => return Ok(e),
            };
        }
    }

    /// A name read as a string constant: a field key.
    fn name_str(&mut self) -> R<Tree> {
        let line = self.line();
        Ok(node("str", line, vec![Tree::Str(self.name()?)]))
    }

    fn call_args(&mut self, line: u32) -> R<Tree> {
        let args = match self.tok() {
            Tok::LParen => {
                self.next()?;
                if self.tok() == Tok::RParen {
                    node("list", line, Vec::new())
                } else {
                    self.expr_list()?
                }
            }
            Tok::LBrace | Tok::Str => return Ok(node("list", line, vec![self.simple()?])),
            _ => return self.error("function arguments expected"),
        };
        self.check_match(Tok::RParen, Tok::LParen, line)?;
        Ok(args)
    }

    /// `{ items and fields }`: positional items and keyed fields go to separate lists.
    fn table(&mut self) -> R<Tree> {
        let line = self.line();
        self.next()?;
        let (base, fields_base) = (self.stack.len(), self.fields.len());
        while self.tok() != Tok::RBrace {
            match self.field()? {
                Ok(field) => self.fields.push(field),
                Err(item) => self.stack.push(item),
            }
            if !self.test(Tok::Comma)? && !self.test(Tok::Semi)? {
                break;
            }
        }
        self.check_match(Tok::RBrace, Tok::LBrace, line)?;
        let (items, fields) = (self.list_from(base), self.fields.split_off(fields_base));
        Ok(node(
            "table",
            line,
            vec![node("list", line, items), node("list", line, fields)],
        ))
    }

    /// One constructor entry: `Ok` a keyed field, `Err` a positional item.
    fn field(&mut self) -> R<Result<Tree, Tree>> {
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
        Ok(Ok(node("field", line, vec![key, self.expr()?])))
    }

    /// `(params) block end` after `function`; a method takes `self` first.
    pub fn body(&mut self, method: bool, line: u32, name: Vec<u8>) -> R<Tree> {
        self.expect(Tok::LParen)?;
        let base = self.stack.len();
        if method {
            self.stack.push(Tree::Str(b"self".to_vec()));
        }
        let vararg = self.tok() != Tok::RParen && self.params()?;
        let params = self.list_from(base);
        self.expect(Tok::RParen)?;
        let outer = std::mem::replace(&mut self.vararg, vararg);
        let block = self.block()?;
        self.vararg = outer;
        self.check_match(Tok::End, Tok::Function, line)?;
        Ok(node(
            "func",
            line,
            vec![
                node("names", line, params),
                Tree::Bool(vararg),
                block,
                Tree::Str(name),
            ],
        ))
    }

    /// A non-empty parameter list onto `stack`; whether it ends with `...`.
    fn params(&mut self) -> R<bool> {
        loop {
            if self.test(Tok::Dots)? {
                return Ok(true);
            }
            if self.tok() != Tok::Name {
                return self.error("<name> or '...' expected");
            }
            let name = self.name()?;
            self.stack.push(Tree::Str(name));
            if !self.test(Tok::Comma)? {
                return Ok(false);
            }
        }
    }
}
