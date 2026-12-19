//! The Lua 5.4 parser, statements: recursive descent over the lexer's current token (one token
//! of lookahead only in table constructors), building Blocks (see `lua` for the shapes). A node
//! is `(tag line kid...)`; its line is Lua's: the line of the current token when the construct is
//! recognised.

use super::lex::{EOF_TEXT, Tok, fixed_text};
use super::tokens::{Tokens, lex};
use crate::block::{Blocks, Head, Kind, Ref};

pub type R<T> = Result<T, String>;

/// Lua's `LUAI_MAXCCALLS`: how deep statements and expressions may nest.
const MAX_SYNTAX_DEPTH: u32 = 200;
const ATTRIB_CONST: &[u8] = b"const";
/// A name node's kids are its line, then its name.
const NAME_KID: usize = 1;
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

pub struct Parser<'a> {
    pub t: Tokens<'a>,
    /// The current token's index.
    pub at: usize,
    /// The store the tree is built in; its build stack holds the children of open nodes.
    pub b: &'a mut Blocks,
    /// Whether the function being parsed takes `...`.
    pub vararg: bool,
    depth: u32,
    /// A table constructor's keyed fields, which interleave with its items on the build stack.
    pub fields: Vec<Ref>,
    /// The names an assignment or a function statement targets, anywhere in the chunk, and
    /// whether it has a goto: facts of the whole chunk, gathered as it is parsed (the chunk node's
    /// last two kids).
    assigned: Vec<Ref>,
    gotos: bool,
    /// The names a local, a parameter or a loop variable declares, anywhere in the chunk: a name
    /// outside it is a global wherever it is read (the chunk node's last kid).
    declared: Vec<Ref>,
}

impl<'a> Parser<'a> {
    pub fn new(b: &'a mut Blocks, src: &'a [u8], chunk: &'a str) -> R<Self> {
        let t = lex(b, src, chunk);
        let p = Parser { t, at: 0, b, vararg: true, depth: 0, fields: Vec::new(), assigned: Vec::new(), gotos: false, declared: Vec::new() };
        p.scanned()?;
        Ok(p)
    }

    /// Opens a node at `line`: its children follow the line on the build stack.
    pub fn open(&mut self, line: u32) -> usize {
        let base = self.b.base();
        let l = self.b.int(i64::from(line));
        self.b.push(l);
        base
    }

    /// Closes the node opened at `base` as a `head` node.
    pub fn close(&mut self, head: Head, base: usize) -> Ref {
        self.b.node(Ref::head(head), base)
    }

    /// The node `(head line kids...)`.
    pub fn node(&mut self, head: Head, line: u32, kids: &[Ref]) -> Ref {
        let base = self.open(line);
        kids.iter().for_each(|&k| self.b.push(k));
        self.close(head, base)
    }

    /// Whether `r` is a node with one of `heads`.
    pub fn headed(&self, r: Ref, heads: &[Head]) -> bool {
        r.kind() == Kind::Node && heads.iter().any(|&h| self.b.head(r.payload()) == Some(Ref::head(h)))
    }

    /// Pushes `r` as a child of the open node.
    pub fn push(&mut self, r: Ref) {
        self.b.push(r);
    }

    pub fn tok(&self) -> Tok {
        self.t.kind[self.at]
    }

    pub fn line(&self) -> u32 {
        self.t.line[self.at]
    }

    /// The current token's payload (`Tokens`).
    pub fn payload(&self) -> Ref {
        self.t.payload[self.at]
    }

    /// Steps to the next token; the end of input stays current.
    pub fn next(&mut self) -> R<()> {
        self.at += usize::from(self.tok() != Tok::Eof);
        self.scanned()
    }

    /// The lexer's error, once the parser reaches where it failed.
    fn scanned(&self) -> R<()> {
        if self.tok() == Tok::Error { Err(self.t.error.clone()) } else { Ok(()) }
    }

    pub fn error<T>(&self, msg: &str) -> R<T> {
        Err(self.t.error(self.at, msg))
    }

    pub fn enter(&mut self) -> R<()> {
        self.depth += 1;
        if self.depth > MAX_SYNTAX_DEPTH {
            return Err("C stack overflow".to_string());
        }
        Ok(())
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

    /// A name, as a string.
    pub fn name(&mut self) -> R<Ref> {
        if self.tok() != Tok::Name {
            return self.expect(Tok::Name).map(|_| Ref::NIL);
        }
        let n = self.payload();
        self.next()?;
        Ok(n)
    }

    /// Whether the token after the current one is `t`; the current token must be a name.
    pub fn peek_is(&mut self, t: Tok) -> R<bool> {
        let at = self.at;
        self.next()?;
        let is = self.tok() == t;
        self.at = at;
        Ok(is)
    }

    fn block_follows(&self) -> bool {
        matches!(
            self.tok(),
            Tok::Else | Tok::Elseif | Tok::End | Tok::Eof | Tok::Until
        )
    }

    pub fn chunk(&mut self) -> R<Ref> {
        let line = self.line();
        let b = self.block()?;
        self.expect(Tok::Eof)?;
        // The chunk's name, the prefix of its compile-time errors.
        let name = self.b.string(self.t.chunk.as_bytes());
        let assigned = std::mem::take(&mut self.assigned);
        let assigned = self.node(Head::List, line, &assigned);
        let declared = std::mem::take(&mut self.declared);
        let declared = self.node(Head::List, line, &declared);
        Ok(self.node(Head::Chunk, line, &[b, name, assigned, Ref::bool(self.gotos), declared]))
    }

    pub fn block(&mut self) -> R<Ref> {
        let base = self.open(self.line());
        while !self.block_follows() {
            if self.tok() == Tok::Return {
                let r = self.return_stat()?;
                self.push(r);
                break;
            }
            if let Some(s) = self.statement()? {
                self.push(s);
            }
        }
        Ok(self.close(Head::Block, base))
    }

    fn statement(&mut self) -> R<Option<Ref>> {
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
                Some(self.node(Head::Break, line, &[]))
            }
            Tok::Goto => {
                self.next()?;
                let label = self.name()?;
                self.gotos = true;
                Some(self.node(Head::Goto, line, &[label]))
            }
            _ => Some(self.expr_stat(line)?),
        };
        self.leave();
        Ok(s)
    }

    fn if_stat(&mut self, line: u32) -> R<Ref> {
        let base = self.open(line);
        loop {
            self.next()?;
            let cond = self.expr()?;
            self.push(cond);
            self.expect(Tok::Then)?;
            let body = self.block()?;
            self.push(body);
            if self.tok() != Tok::Elseif {
                break;
            }
        }
        if self.test(Tok::Else)? {
            let body = self.block()?;
            self.push(body);
        }
        self.check_match(Tok::End, Tok::If, line)?;
        Ok(self.close(Head::If, base))
    }

    fn while_stat(&mut self, line: u32) -> R<Ref> {
        self.next()?;
        let cond = self.expr()?;
        self.expect(Tok::Do)?;
        let body = self.block()?;
        self.check_match(Tok::End, Tok::While, line)?;
        Ok(self.node(Head::While, line, &[cond, body]))
    }

    fn do_stat(&mut self, line: u32) -> R<Ref> {
        self.next()?;
        let body = self.block()?;
        self.check_match(Tok::End, Tok::Do, line)?;
        Ok(self.node(Head::Do, line, &[body]))
    }

    fn repeat_stat(&mut self, line: u32) -> R<Ref> {
        self.next()?;
        let body = self.block()?;
        self.check_match(Tok::Until, Tok::Repeat, line)?;
        let cond = self.expr()?;
        Ok(self.node(Head::Repeat, line, &[body, cond]))
    }

    fn for_stat(&mut self, line: u32) -> R<Ref> {
        self.next()?;
        let first = self.name()?;
        self.declare(first);
        match self.tok() {
            Tok::Assign => self.for_num(line, first),
            Tok::Comma | Tok::In => self.for_in(line, first),
            _ => self.error("'=' or 'in' expected"),
        }
    }

    fn for_body(&mut self, line: u32) -> R<Ref> {
        self.expect(Tok::Do)?;
        let body = self.block()?;
        self.check_match(Tok::End, Tok::For, line)?;
        Ok(body)
    }

    fn for_num(&mut self, line: u32, var: Ref) -> R<Ref> {
        self.next()?;
        let start = self.expr()?;
        self.expect(Tok::Comma)?;
        let limit = self.expr()?;
        let step = if self.test(Tok::Comma)? { self.expr()? } else { Ref::NIL };
        let body = self.for_body(line)?;
        Ok(self.node(Head::ForNum, line, &[var, start, limit, step, body]))
    }

    fn for_in(&mut self, line: u32, first: Ref) -> R<Ref> {
        let base = self.open(line);
        self.push(first);
        while self.test(Tok::Comma)? {
            let name = self.name()?;
            self.declare(name);
            self.push(name);
        }
        let names = self.close(Head::Names, base);
        self.expect(Tok::In)?;
        let exprs = self.expr_list()?;
        let body = self.for_body(line)?;
        Ok(self.node(Head::ForIn, line, &[names, exprs, body]))
    }

    /// `function a.b.c:m (...) ... end`: the target is the name or index chain, a method adds
    /// `self`, and the function's name is the path as written.
    fn function_stat(&mut self, line: u32) -> R<Ref> {
        self.next()?;
        let first = self.name()?;
        let mut path = self.b.syms.bytes(first.payload()).to_vec();
        let mut target = self.node(Head::Name, line, &[first]);
        let mut method = false;
        while matches!(self.tok(), Tok::Dot | Tok::Colon) && !method {
            method = self.tok() == Tok::Colon;
            path.push(if method { b':' } else { b'.' });
            self.next()?;
            let key = self.name()?;
            path.extend_from_slice(self.b.syms.bytes(key.payload()));
            let key = self.node(Head::Str, line, &[key]);
            target = self.node(Head::Index, line, &[target, key]);
        }
        let name = self.b.string(&path);
        let func = self.body(method, line, name)?;
        self.assign(target);
        Ok(self.node(Head::Function, line, &[target, func]))
    }

    fn local_stat(&mut self, line: u32) -> R<Ref> {
        self.next()?;
        if self.test(Tok::Function)? {
            let name = self.name()?;
            self.declare(name);
            let func = self.body(false, line, name)?;
            return Ok(self.node(Head::LocalFunc, line, &[name, func]));
        }
        let base = self.open(line);
        let mut closes = 0;
        loop {
            let name = self.name()?;
            self.declare(name);
            let entry = match self.attrib()? {
                None => name,
                Some(a) => {
                    closes += usize::from(self.b.syms.bytes(a.payload()) == ATTRIB_CLOSE);
                    self.node(Head::Attrib, line, &[name, a])
                }
            };
            self.push(entry);
            if closes > 1 {
                return Err(self.t.error_at_line(self.at, "multiple to-be-closed variables in local list"));
            }
            if !self.test(Tok::Comma)? {
                break;
            }
        }
        let names = self.close(Head::Names, base);
        let exprs = if self.test(Tok::Assign)? { self.expr_list()? } else { self.node(Head::List, line, &[]) };
        Ok(self.node(Head::Local, line, &[names, exprs]))
    }

    /// `<const>` or `<close>` after a local's name.
    fn attrib(&mut self) -> R<Option<Ref>> {
        if !self.test(Tok::Lt)? {
            return Ok(None);
        }
        let a = self.name()?;
        self.expect(Tok::Gt)?;
        let text = self.b.syms.bytes(a.payload());
        if text != ATTRIB_CONST && text != ATTRIB_CLOSE {
            let msg = format!("unknown attribute '{}'", String::from_utf8_lossy(text));
            return Err(self.t.error_at_line(self.at, &msg));
        }
        Ok(Some(a))
    }

    fn label_stat(&mut self, line: u32) -> R<Ref> {
        self.next()?;
        let name = self.name()?;
        self.expect(Tok::DColon)?;
        Ok(self.node(Head::Label, line, &[name]))
    }

    fn return_stat(&mut self) -> R<Ref> {
        let line = self.line();
        self.next()?;
        let exprs = if self.block_follows() || self.tok() == Tok::Semi { self.node(Head::List, line, &[]) } else { self.expr_list()? };
        self.test(Tok::Semi)?;
        Ok(self.node(Head::Return, line, &[exprs]))
    }

    /// A call statement, or an assignment `targets = exprs`.
    fn expr_stat(&mut self, line: u32) -> R<Ref> {
        let first = self.suffixed()?;
        if !matches!(self.tok(), Tok::Assign | Tok::Comma) {
            if !self.headed(first, &[Head::Call, Head::Method]) {
                return self.error("syntax error");
            }
            return Ok(self.node(Head::CallStat, line, &[first]));
        }
        let first = self.target(first)?;
        let mut targets = vec![first];
        while self.test(Tok::Comma)? {
            let t = self.suffixed()?;
            targets.push(self.target(t)?);
        }
        targets.iter().for_each(|&t| self.assign(t));
        let base = self.open(line);
        targets.into_iter().for_each(|t| self.push(t));
        let targets = self.close(Head::List, base);
        self.expect(Tok::Assign)?;
        let exprs = self.expr_list()?;
        Ok(self.node(Head::Assign, line, &[targets, exprs]))
    }

    /// Records `name` as declared: a local, a parameter or a loop variable.
    pub fn declare(&mut self, name: Ref) {
        self.declared.push(name);
    }

    /// Records target `t`'s name when it is a name.
    fn assign(&mut self, t: Ref) {
        if self.headed(t, &[Head::Name]) {
            let name = self.b.kids(t.payload())[NAME_KID];
            self.assigned.push(name);
        }
    }

    fn target(&self, t: Ref) -> R<Ref> {
        if self.headed(t, &[Head::Name, Head::Index]) { Ok(t) } else { self.error("syntax error") }
    }
}
