//! The Lua 5.4 parser, statements: recursive descent over the lexer's current token (one token
//! of lookahead only in table constructors), building the `Tree` encoding of `tree.rs` through a
//! `Build` (a `Tree`, or the heap data directly). Node lines are Lua's: the line of the current
//! token when the construct is recognised.

use super::lex::{EOF_TEXT, Lexer, Near, Tok, fixed_text};
use crate::tree::Build;

pub type R<T> = Result<T, String>;

/// Lua's `LUAI_MAXCCALLS`: how deep statements and expressions may nest.
const MAX_SYNTAX_DEPTH: u32 = 200;
const ATTRIB_CONST: &[u8] = b"const";
const ATTRIB_CLOSE: &[u8] = b"close";

/// How a token reads in "X expected": quoted when fixed, `<name>` style otherwise.
fn token_name(t: Tok) -> String {
    match (t, fixed_text(t)) {
        (_, Some(s)) => format!("'{s}'"),
        (Tok::Eof, None) => EOF_TEXT.to_string(),
        (Tok::Str, None) => "<string>".to_string(),
        (Tok::Int, None) => "<integer>".to_string(),
        (Tok::Float, None) => "<number>".to_string(),
        _ => "<name>".to_string(),
    }
}

pub struct Parser<'a, B: Build> {
    pub lx: Lexer<'a>,
    pub b: &'a mut B,
    /// Whether the function being parsed takes `...`.
    pub vararg: bool,
    depth: u32,
    /// Scratch for the lists being built, nested ones above outer ones: a finished list leaves
    /// with one exact allocation instead of a chain of regrowths.
    pub stack: Vec<B::T>,
    /// The same for a table constructor's keyed fields, which interleave with its items.
    pub fields: Vec<B::T>,
}

impl<'a, B: Build> Parser<'a, B> {
    pub fn new(src: &'a [u8], chunk: &'a str, b: &'a mut B) -> R<Self> {
        let mut lx = Lexer::new(src, chunk);
        lx.next()?;
        Ok(Parser {
            lx,
            b,
            vararg: true,
            depth: 0,
            stack: Vec::new(),
            fields: Vec::new(),
        })
    }

    pub fn tok(&self) -> Tok {
        self.lx.tok
    }

    pub fn line(&self) -> u32 {
        self.lx.line
    }

    pub fn next(&mut self) -> R<()> {
        self.lx.next()
    }

    pub fn error<T>(&self, msg: &str) -> R<T> {
        Err(self.lx.error(msg, Near::Token))
    }

    pub fn enter(&mut self) -> R<()> {
        self.depth += 1;
        if self.depth > MAX_SYNTAX_DEPTH {
            return Err("C stack overflow".to_string());
        }
        Ok(())
    }

    /// The list pushed on `stack` since `base`.
    pub fn list_from(&mut self, base: usize) -> Vec<B::T> {
        self.stack.split_off(base)
    }

    pub fn leave(&mut self) {
        self.depth -= 1;
    }

    pub fn test(&mut self, t: Tok) -> R<bool> {
        if self.tok() != t {
            return Ok(false);
        }
        self.next()?;
        Ok(true)
    }

    pub fn expect(&mut self, t: Tok) -> R<()> {
        if self.tok() != t {
            return self.error(&format!("{} expected", token_name(t)));
        }
        self.next()
    }

    /// Closes a construct opened by `who` at `line`, naming the opener when it is on another line.
    pub fn check_match(&mut self, what: Tok, who: Tok, line: u32) -> R<()> {
        if self.tok() == what {
            return self.next();
        }
        if line == self.line() {
            return self.expect(what);
        }
        self.error(&format!(
            "{} expected (to close {} at line {line})",
            token_name(what),
            token_name(who)
        ))
    }

    pub fn name(&mut self) -> R<Vec<u8>> {
        if self.tok() != Tok::Name {
            return self.expect(Tok::Name).map(|_| Vec::new());
        }
        let n = self.lx.span().to_vec();
        self.next()?;
        Ok(n)
    }

    /// Whether the token after the current one is `t`; the current token must be a name.
    pub fn peek_is(&mut self, t: Tok) -> R<bool> {
        let at = self.lx.cursor();
        self.next()?;
        let is = self.tok() == t;
        self.lx.restore(at);
        Ok(is)
    }

    fn block_follows(&self) -> bool {
        matches!(
            self.tok(),
            Tok::Else | Tok::Elseif | Tok::End | Tok::Eof | Tok::Until
        )
    }

    /// Node `tag` at `line` over `kids`.
    pub fn node(&mut self, tag: &'static str, line: u32, kids: Vec<B::T>) -> B::T {
        self.b.node(tag, line, kids)
    }
    /// The string leaf of a name read.
    pub fn name_leaf(&mut self) -> R<B::T> {
        let n = self.name()?;
        Ok(self.b.str(&n))
    }

    pub fn chunk(&mut self) -> R<B::T> {
        let line = self.line();
        let b = self.block()?;
        self.expect(Tok::Eof)?;
        Ok(self.node("chunk", line, vec![b]))
    }

    pub fn block(&mut self) -> R<B::T> {
        let line = self.line();
        let base = self.stack.len();
        while !self.block_follows() {
            if self.tok() == Tok::Return {
                let r = self.return_stat()?;
                self.stack.push(r);
                break;
            }
            if let Some(s) = self.statement()? {
                self.stack.push(s);
            }
        }
        let stats = self.list_from(base);
        Ok(self.node("block", line, stats))
    }

    fn statement(&mut self) -> R<Option<B::T>> {
        self.enter()?;
        let line = self.line();
        let s = match self.tok() {
            Tok::Semi => {
                self.next()?;
                None
            }
            Tok::If => Some(self.if_stat(line)?),
            Tok::While => Some(self.while_stat(line)?),
            Tok::Do => Some(self.do_stat(line)?),
            Tok::For => Some(self.for_stat(line)?),
            Tok::Repeat => Some(self.repeat_stat(line)?),
            Tok::Function => Some(self.function_stat(line)?),
            Tok::Local => Some(self.local_stat(line)?),
            Tok::DColon => Some(self.label_stat(line)?),
            Tok::Break => {
                self.next()?;
                Some(self.node("break", line, Vec::new()))
            }
            Tok::Goto => {
                self.next()?;
                let label = self.name_leaf()?;
                Some(self.node("goto", line, vec![label]))
            }
            _ => Some(self.expr_stat(line)?),
        };
        self.leave();
        Ok(s)
    }

    fn if_stat(&mut self, line: u32) -> R<B::T> {
        let base = self.stack.len();
        loop {
            self.next()?;
            let cond = self.expr()?;
            self.stack.push(cond);
            self.expect(Tok::Then)?;
            let body = self.block()?;
            self.stack.push(body);
            if self.tok() != Tok::Elseif {
                break;
            }
        }
        if self.test(Tok::Else)? {
            let body = self.block()?;
            self.stack.push(body);
        }
        self.check_match(Tok::End, Tok::If, line)?;
        let arms = self.list_from(base);
        Ok(self.node("if", line, arms))
    }

    fn while_stat(&mut self, line: u32) -> R<B::T> {
        self.next()?;
        let cond = self.expr()?;
        self.expect(Tok::Do)?;
        let body = self.block()?;
        self.check_match(Tok::End, Tok::While, line)?;
        Ok(self.node("while", line, vec![cond, body]))
    }

    fn do_stat(&mut self, line: u32) -> R<B::T> {
        self.next()?;
        let body = self.block()?;
        self.check_match(Tok::End, Tok::Do, line)?;
        Ok(self.node("do", line, vec![body]))
    }

    fn repeat_stat(&mut self, line: u32) -> R<B::T> {
        self.next()?;
        let body = self.block()?;
        self.check_match(Tok::Until, Tok::Repeat, line)?;
        let cond = self.expr()?;
        Ok(self.node("repeat", line, vec![body, cond]))
    }

    fn for_stat(&mut self, line: u32) -> R<B::T> {
        self.next()?;
        let first = self.name()?;
        match self.tok() {
            Tok::Assign => self.for_num(line, first),
            Tok::Comma | Tok::In => self.for_in(line, first),
            _ => self.error("'=' or 'in' expected"),
        }
    }

    fn for_body(&mut self, line: u32) -> R<B::T> {
        self.expect(Tok::Do)?;
        let body = self.block()?;
        self.check_match(Tok::End, Tok::For, line)?;
        Ok(body)
    }

    fn for_num(&mut self, line: u32, var: Vec<u8>) -> R<B::T> {
        self.next()?;
        let start = self.expr()?;
        self.expect(Tok::Comma)?;
        let limit = self.expr()?;
        let step = if self.test(Tok::Comma)? {
            self.expr()?
        } else {
            self.b.nil()
        };
        let body = self.for_body(line)?;
        let var = self.b.str(&var);
        Ok(self.node("fornum", line, vec![var, start, limit, step, body]))
    }

    fn for_in(&mut self, line: u32, first: Vec<u8>) -> R<B::T> {
        let base = self.stack.len();
        let first = self.b.str(&first);
        self.stack.push(first);
        while self.test(Tok::Comma)? {
            let name = self.name_leaf()?;
            self.stack.push(name);
        }
        let names = self.list_from(base);
        self.expect(Tok::In)?;
        let exprs = self.expr_list()?;
        let body = self.for_body(line)?;
        let names = self.node("names", line, names);
        Ok(self.node("forin", line, vec![names, exprs, body]))
    }

    /// `function a.b.c:m (...) ... end`: the target is the name or index chain, a method adds
    /// `self`, and the function's name is the path as written.
    fn function_stat(&mut self, line: u32) -> R<B::T> {
        self.next()?;
        let mut path = self.name()?;
        let first = self.b.str(&path);
        let mut target = self.node("name", line, vec![first]);
        let mut method = false;
        while matches!(self.tok(), Tok::Dot | Tok::Colon) && !method {
            method = self.tok() == Tok::Colon;
            path.push(if method { b':' } else { b'.' });
            self.next()?;
            let key = self.name()?;
            path.extend_from_slice(&key);
            let key = self.b.str(&key);
            let key = self.node("str", line, vec![key]);
            target = self.node("index", line, vec![target, key]);
        }
        let func = self.body(method, line, path)?;
        Ok(self.node("function", line, vec![target, func]))
    }

    fn local_stat(&mut self, line: u32) -> R<B::T> {
        self.next()?;
        if self.test(Tok::Function)? {
            let name = self.name()?;
            let func = self.body(false, line, name.clone())?;
            let name = self.b.str(&name);
            return Ok(self.node("localfunc", line, vec![name, func]));
        }
        let base = self.stack.len();
        let mut closes = 0;
        loop {
            let name = self.name_leaf()?;
            let entry = match self.attrib()? {
                None => name,
                Some(a) => {
                    closes += usize::from(a == ATTRIB_CLOSE);
                    let a = self.b.str(&a);
                    self.node("attrib", line, vec![name, a])
                }
            };
            self.stack.push(entry);
            if closes > 1 {
                return Err(self.lx.error(
                    "multiple to-be-closed variables in local list",
                    Near::Nothing,
                ));
            }
            if !self.test(Tok::Comma)? {
                break;
            }
        }
        let names = self.list_from(base);
        let exprs = if self.test(Tok::Assign)? {
            self.expr_list()?
        } else {
            self.node("list", line, Vec::new())
        };
        let names = self.node("names", line, names);
        Ok(self.node("local", line, vec![names, exprs]))
    }

    /// `<const>` or `<close>` after a local's name.
    fn attrib(&mut self) -> R<Option<Vec<u8>>> {
        if !self.test(Tok::Lt)? {
            return Ok(None);
        }
        let a = self.name()?;
        self.expect(Tok::Gt)?;
        if a != ATTRIB_CONST && a != ATTRIB_CLOSE {
            let msg = format!("unknown attribute '{}'", String::from_utf8_lossy(&a));
            return Err(self.lx.error(&msg, Near::Nothing));
        }
        Ok(Some(a))
    }

    fn label_stat(&mut self, line: u32) -> R<B::T> {
        self.next()?;
        let name = self.name_leaf()?;
        self.expect(Tok::DColon)?;
        Ok(self.node("label", line, vec![name]))
    }

    fn return_stat(&mut self) -> R<B::T> {
        let line = self.line();
        self.next()?;
        let exprs = if self.block_follows() || self.tok() == Tok::Semi {
            self.node("list", line, Vec::new())
        } else {
            self.expr_list()?
        };
        self.test(Tok::Semi)?;
        Ok(self.node("return", line, vec![exprs]))
    }

    /// A call statement, or an assignment `targets = exprs`.
    fn expr_stat(&mut self, line: u32) -> R<B::T> {
        let first = self.suffixed()?;
        if !matches!(self.tok(), Tok::Assign | Tok::Comma) {
            if self.b.is_node(&first, &["call", "method"]) {
                return Ok(self.node("callstat", line, vec![first]));
            }
            return self.error("syntax error");
        }
        let base = self.stack.len();
        let first = self.target(first)?;
        self.stack.push(first);
        while self.test(Tok::Comma)? {
            let t = self.suffixed()?;
            let t = self.target(t)?;
            self.stack.push(t);
        }
        let targets = self.list_from(base);
        self.expect(Tok::Assign)?;
        let exprs = self.expr_list()?;
        let targets = self.node("list", line, targets);
        Ok(self.node("assign", line, vec![targets, exprs]))
    }

    fn target(&self, t: B::T) -> R<B::T> {
        if self.b.is_node(&t, &["name", "index"]) { Ok(t) } else { self.error("syntax error") }
    }
}
