//! Recursive-descent parser for Lua 5.1 (manual §8), plus `goto`/labels.

mod expr;

use crate::ast::{Block, Expr, Function, Stat, Var};
use crate::lex::{Tok, Token};
use crate::Error;

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    /// The function being parsed calls out (`Function::calls`).
    calls: bool,
}

/// Parse a chunk: a block that is the body of a vararg function.
pub fn parse_chunk(tokens: Vec<Token>) -> Result<Function, Error> {
    let mut parser = Parser { tokens, pos: 0, calls: false };
    let body = parser.block()?;
    if parser.tok() != &Tok::Eof {
        return Err(parser.error("'<eof>' expected"));
    }
    Ok(Function { params: Vec::new(), vararg: true, body, calls: parser.calls, compat_arg: None })
}

/// Tokens that end a block.
const BLOCK_END: [&str; 5] = ["end", "else", "elseif", "until", "return"];

impl Parser {
    fn tok(&self) -> &Tok {
        &self.tokens[self.pos].tok
    }

    fn line(&self) -> u32 {
        self.tokens[self.pos].line
    }

    fn error(&self, message: &str) -> Error {
        Error::new(self.line(), &format!("{message} near {}", self.tok().lua_text()))
    }

    fn is(&self, sym: &str) -> bool {
        matches!(self.tok(), Tok::Sym(s) if *s == sym)
    }

    fn accept(&mut self, sym: &str) -> bool {
        let found = self.is(sym);
        self.pos += usize::from(found);
        found
    }

    fn expect(&mut self, sym: &str) -> Result<(), Error> {
        if self.accept(sym) {
            Ok(())
        } else {
            Err(self.error(&format!("'{sym}' expected")))
        }
    }

    fn name(&mut self) -> Result<String, Error> {
        match self.tok().clone() {
            Tok::Name(name) => {
                self.pos += 1;
                Ok(name)
            }
            _ => Err(self.error("<name> expected")),
        }
    }

    fn var(&mut self) -> Result<Var, Error> {
        Ok(Var { name: self.name()?, slot: 0 })
    }

    fn block(&mut self) -> Result<Block, Error> {
        let mut block = Block::default();
        loop {
            if self.tok() == &Tok::Eof || BLOCK_END.iter().any(|sym| self.is(sym)) {
                break;
            }
            let line = self.line();
            if let Some(stat) = self.statement()? {
                block.stats.push(stat);
                block.lines.push(line);
            }
        }
        if self.accept("return") {
            let at_end = self.tok() == &Tok::Eof || BLOCK_END.iter().any(|sym| self.is(sym)) || self.is(";");
            block.ret = Some(if at_end { Vec::new() } else { self.expr_list()? });
            self.accept(";");
        }
        Ok(block)
    }

    fn statement(&mut self) -> Result<Option<Stat>, Error> {
        let Tok::Sym(sym) = *self.tok() else {
            return self.expr_statement().map(Some);
        };
        let stat = match sym {
            ";" => {
                self.pos += 1;
                return Ok(None);
            }
            "if" => self.if_statement()?,
            "while" => self.while_statement()?,
            "do" => {
                self.pos += 1;
                let body = self.block()?;
                self.expect("end")?;
                Stat::Do(body)
            }
            "for" => self.for_statement()?,
            "repeat" => self.repeat_statement()?,
            "function" => self.function_statement()?,
            "local" => self.local_statement()?,
            _ => return self.jump_statement(sym).map(Some),
        };
        Ok(Some(stat))
    }

    fn jump_statement(&mut self, sym: &str) -> Result<Stat, Error> {
        match sym {
            "break" => {
                self.pos += 1;
                Ok(Stat::Break)
            }
            "goto" => {
                self.pos += 1;
                Ok(Stat::Goto(self.name()?))
            }
            "::" => {
                self.pos += 1;
                let label = self.name()?;
                self.expect("::")?;
                Ok(Stat::Label(label))
            }
            _ => self.expr_statement(),
        }
    }

    fn if_statement(&mut self) -> Result<Stat, Error> {
        let mut arms = Vec::new();
        let mut otherwise = None;
        loop {
            self.pos += 1; // `if` or `elseif`
            let cond = self.expr()?;
            self.expect("then")?;
            arms.push((cond, self.block()?));
            if self.is("elseif") {
                continue;
            }
            if self.accept("else") {
                otherwise = Some(self.block()?);
            }
            self.expect("end")?;
            return Ok(Stat::If(arms, otherwise));
        }
    }

    fn while_statement(&mut self) -> Result<Stat, Error> {
        self.pos += 1;
        let cond = self.expr()?;
        self.expect("do")?;
        let body = self.block()?;
        self.expect("end")?;
        Ok(Stat::While(cond, body))
    }

    fn repeat_statement(&mut self) -> Result<Stat, Error> {
        self.pos += 1;
        let body = self.block()?;
        self.expect("until")?;
        Ok(Stat::Repeat(body, self.expr()?))
    }

    fn for_statement(&mut self) -> Result<Stat, Error> {
        self.pos += 1;
        let first = self.var()?;
        if self.accept("=") {
            let start = self.expr()?;
            self.expect(",")?;
            let limit = self.expr()?;
            let step = if self.accept(",") { Some(self.expr()?) } else { None };
            self.expect("do")?;
            let body = self.block()?;
            self.expect("end")?;
            return Ok(Stat::NumericFor(first, start, limit, step, body));
        }
        let mut vars = vec![first];
        while self.accept(",") {
            vars.push(self.var()?);
        }
        self.expect("in")?;
        self.calls = true;
        let exprs = self.expr_list()?;
        self.expect("do")?;
        let body = self.block()?;
        self.expect("end")?;
        Ok(Stat::GenericFor(vars, exprs, body))
    }

    /// `function a.b.c:m() end` assigns a function to a path; `:` adds `self`.
    fn function_statement(&mut self) -> Result<Stat, Error> {
        self.pos += 1;
        let mut target = Expr::Name(self.name()?);
        while self.accept(".") {
            target = Expr::Index(Box::new(target), Box::new(Expr::Str(self.name()?.into_bytes())));
        }
        let method = self.accept(":");
        if method {
            target = Expr::Index(Box::new(target), Box::new(Expr::Str(self.name()?.into_bytes())));
        }
        let mut function = self.function_body()?;
        if method {
            function.params.insert(0, Var { name: "self".into(), slot: 0 });
        }
        Ok(Stat::Assign(vec![target], vec![Expr::Function(Box::new(function))]))
    }

    fn local_statement(&mut self) -> Result<Stat, Error> {
        self.pos += 1;
        if self.accept("function") {
            let var = self.var()?;
            return Ok(Stat::LocalFunction(var, Box::new(self.function_body()?)));
        }
        let mut vars = vec![self.local_name()?];
        while self.accept(",") {
            vars.push(self.local_name()?);
        }
        let exprs = if self.accept("=") { self.expr_list()? } else { Vec::new() };
        Ok(Stat::Local(vars, exprs))
    }

    /// A local's name, ignoring a Lua 5.4 attribute (`<const>`, `<close>`).
    fn local_name(&mut self) -> Result<Var, Error> {
        let var = self.var()?;
        if self.accept("<") {
            self.name()?;
            self.expect(">")?;
        }
        Ok(var)
    }

    fn expr_statement(&mut self) -> Result<Stat, Error> {
        let first = self.suffixed_expr()?;
        if !self.is("=") && !self.is(",") {
            if !matches!(first, Expr::Call(..) | Expr::Method(..)) {
                return Err(self.error("syntax error"));
            }
            return Ok(Stat::Expr(first));
        }
        let mut targets = vec![first];
        while self.accept(",") {
            targets.push(self.suffixed_expr()?);
        }
        self.expect("=")?;
        if targets.iter().any(|t| !matches!(t, Expr::Name(_) | Expr::Index(..))) {
            return Err(self.error("cannot assign"));
        }
        Ok(Stat::Assign(targets, self.expr_list()?))
    }

    fn function_body(&mut self) -> Result<Function, Error> {
        self.expect("(")?;
        let mut params = Vec::new();
        let mut vararg = false;
        if !self.is(")") {
            loop {
                if self.accept("...") {
                    vararg = true;
                    break;
                }
                params.push(self.var()?);
                if !self.accept(",") {
                    break;
                }
            }
        }
        self.expect(")")?;
        let outer = std::mem::replace(&mut self.calls, false);
        let body = self.block()?;
        self.expect("end")?;
        let calls = std::mem::replace(&mut self.calls, outer);
        Ok(Function { params, vararg, body, calls, compat_arg: None })
    }
}
