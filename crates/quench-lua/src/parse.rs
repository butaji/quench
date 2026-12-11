//! Recursive-descent parser for Lua 5.1 (manual §8), plus `goto`/labels. Names resolve as
//! they are read (`resolve`).

mod expr;

use crate::ast::{Block, Expr, Function, Stat, Var};
use crate::lex::{byte_text, Tok, Token};
use crate::resolve::Resolver;
use crate::Error;

pub struct Parser<'s> {
    tokens: Vec<Token>,
    pos: usize,
    /// The function being parsed calls out (`Function::calls`).
    calls: bool,
    /// The source, which error messages quote tokens from.
    src: &'s [u8],
    /// Nested blocks and subexpressions being parsed (`lparser.c` enterlevel).
    depth: u32,
    scopes: Resolver,
}

/// `LUAI_MAXCCALLS`: the deepest nesting of blocks and subexpressions a chunk may have.
const MAX_SYNTAX_LEVELS: u32 = 200;

/// Parse a chunk of `src`: a block that is the body of a vararg function. Returns it with the
/// number of local slots it declares.
pub fn parse_chunk(tokens: Vec<Token>, src: &[u8]) -> Result<(Function, u32), Error> {
    let mut parser = Parser { tokens, pos: 0, calls: false, src, depth: 0, scopes: Resolver::chunk() };
    let body = parser.block()?;
    if parser.tok() != &Tok::Eof {
        return Err(parser.error("'<eof>' expected"));
    }
    let chunk = Function { params: Vec::new(), vararg: true, body, calls: parser.calls, compat_arg: None, lines: (0, 0), first_slot: 0, upvalues: 0 };
    Ok((chunk, parser.scopes.slots()))
}

/// Tokens that end a block.
const BLOCK_END: [&str; 5] = ["end", "else", "elseif", "until", "return"];

impl Parser<'_> {
    fn tok(&self) -> &Tok {
        &self.tokens[self.pos].tok
    }

    fn line(&self) -> u32 {
        self.tokens[self.pos].line
    }

    /// `llex.c` `lexerror`: the message, near the current token's source text.
    fn error(&self, message: &str) -> Error {
        let token = &self.tokens[self.pos];
        let text = if token.tok == Tok::Eof { "<eof>".to_owned() } else { byte_text(&self.src[token.start..token.end]) };
        self.error_here(format!("{message} near '{text}'"))
    }

    /// An error at the current token: the lexer has read it and the byte after it.
    fn error_here(&self, message: String) -> Error {
        Error::settled(self.line(), message, self.tokens[self.pos].end + 1)
    }

    /// One more level of nesting; the caller leaves it (`depth -= 1`) once parsed.
    fn enter_level(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > MAX_SYNTAX_LEVELS {
            return Err(self.error_here("chunk has too many syntax levels".to_owned()));
        }
        Ok(())
    }

    /// `lparser.c` `check_match`: the token closing `who`, opened on line `line`.
    fn expect_match(&mut self, what: &str, who: &str, line: u32) -> Result<(), Error> {
        if self.accept(what) {
            return Ok(());
        }
        if line == self.line() {
            return Err(self.error(&format!("'{what}' expected")));
        }
        Err(self.error(&format!("'{what}' expected (to close '{who}' at line {line})")))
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

    /// Bring `vars` into scope; they are visible from the next statement.
    fn declare(&mut self, vars: &mut [Var]) -> Result<(), Error> {
        for var in vars {
            self.scopes.declare(var).map_err(|message| self.error_here(message))?;
        }
        Ok(())
    }

    /// The local or global a name read here denotes.
    fn resolve(&mut self, name: String) -> Result<Expr, Error> {
        self.scopes.name(name).map_err(|message| self.error_here(message))
    }

    /// A block in a scope of its own.
    fn block(&mut self) -> Result<Block, Error> {
        let mark = self.scopes.mark();
        let block = self.block_contents()?;
        self.scopes.close(mark);
        Ok(block)
    }

    /// A block's statements, in the scope the caller opened.
    fn block_contents(&mut self) -> Result<Block, Error> {
        self.enter_level()?;
        let mut block = Block::default();
        loop {
            if self.tok() == &Tok::Eof || BLOCK_END.iter().any(|sym| self.is(sym)) {
                break;
            }
            let line = self.line();
            // Lua 5.1 (`lparser.c` chunk): a statement and an optional `;`; `break`, like
            // `return`, is the last statement of its block.
            let stat = self.statement()?;
            self.accept(";");
            let last = matches!(stat, Stat::Break);
            block.stats.push(stat);
            block.lines.push(line);
            if last {
                break;
            }
        }
        block.ret_line = self.line();
        if self.accept("return") {
            let at_end = self.tok() == &Tok::Eof || BLOCK_END.iter().any(|sym| self.is(sym)) || self.is(";");
            block.ret = Some(if at_end { Vec::new() } else { self.expr_list()? });
            self.accept(";");
        }
        self.depth -= 1;
        Ok(block)
    }

    fn statement(&mut self) -> Result<Stat, Error> {
        let Tok::Sym(sym) = *self.tok() else {
            return self.expr_statement();
        };
        let line = self.line();
        Ok(match sym {
            "if" => self.if_statement(line)?,
            "while" => self.while_statement(line)?,
            "do" => {
                self.pos += 1;
                let body = self.block()?;
                self.expect_match("end", "do", line)?;
                Stat::Do(body)
            }
            "for" => self.for_statement(line)?,
            "repeat" => self.repeat_statement(line)?,
            "function" => self.function_statement()?,
            "local" => self.local_statement()?,
            _ => self.jump_statement(sym)?,
        })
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

    fn if_statement(&mut self, line: u32) -> Result<Stat, Error> {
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
            self.expect_match("end", "if", line)?;
            return Ok(Stat::If(arms, otherwise));
        }
    }

    fn while_statement(&mut self, line: u32) -> Result<Stat, Error> {
        self.pos += 1;
        let cond = self.expr()?;
        self.expect("do")?;
        let body = self.block()?;
        self.expect_match("end", "while", line)?;
        Ok(Stat::While(cond, body))
    }

    /// The condition is in the body's scope (§2.4.4).
    fn repeat_statement(&mut self, line: u32) -> Result<Stat, Error> {
        self.pos += 1;
        let mark = self.scopes.mark();
        let body = self.block_contents()?;
        self.expect_match("until", "repeat", line)?;
        let cond = self.expr()?;
        self.scopes.close(mark);
        Ok(Stat::Repeat(body, cond))
    }

    fn for_statement(&mut self, line: u32) -> Result<Stat, Error> {
        self.pos += 1;
        let mut first = self.var()?;
        if self.accept("=") {
            let start = self.expr()?;
            self.expect(",")?;
            let limit = self.expr()?;
            let step = if self.accept(",") { Some(self.expr()?) } else { None };
            self.expect("do")?;
            let body = self.loop_body(std::slice::from_mut(&mut first))?;
            self.expect_match("end", "for", line)?;
            return Ok(Stat::NumericFor(first, start, limit, step, body));
        }
        let mut vars = vec![first];
        while self.accept(",") {
            vars.push(self.var()?);
        }
        self.expect("in")?;
        self.calls = true;
        let explist_line = self.line();
        let exprs = self.expr_list()?;
        self.expect("do")?;
        let body = self.loop_body(&mut vars)?;
        self.expect_match("end", "for", line)?;
        Ok(Stat::GenericFor(vars, exprs, body, explist_line))
    }

    /// A `for` body, its control variables in scope.
    fn loop_body(&mut self, vars: &mut [Var]) -> Result<Block, Error> {
        let mark = self.scopes.mark();
        self.declare(vars)?;
        let body = self.block_contents()?;
        self.scopes.close(mark);
        Ok(body)
    }

    /// `function a.b.c:m() end` assigns a function to a path; `:` adds `self`.
    fn function_statement(&mut self) -> Result<Stat, Error> {
        self.pos += 1;
        let name = self.name()?;
        let mut target = self.resolve(name)?;
        while self.accept(".") {
            target = Expr::Index(Box::new(target), Box::new(Expr::Str(self.name()?.into_bytes())));
        }
        let method = self.accept(":");
        if method {
            target = Expr::Index(Box::new(target), Box::new(Expr::Str(self.name()?.into_bytes())));
        }
        let function = self.function_body(method)?;
        Ok(Stat::Assign(vec![target], vec![Expr::Function(Box::new(function))]))
    }

    fn local_statement(&mut self) -> Result<Stat, Error> {
        self.pos += 1;
        if self.accept("function") {
            let mut var = self.var()?;
            self.declare(std::slice::from_mut(&mut var))?;
            return Ok(Stat::LocalFunction(var, Box::new(self.function_body(false)?)));
        }
        let mut vars = vec![self.local_name()?];
        while self.accept(",") {
            self.scopes.room(vars.len()).map_err(|message| self.error_here(message))?;
            vars.push(self.local_name()?);
        }
        let exprs = if self.accept("=") { self.expr_list()? } else { Vec::new() };
        self.declare(&mut vars)?;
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
            return match first {
                Expr::Call(..) | Expr::Method(..) => Ok(Stat::Expr(first)),
                Expr::Local(_) | Expr::Global(_) | Expr::Index(..) => Err(self.error("'=' expected")),
                _ => Err(self.error("syntax error")),
            };
        }
        let mut targets = vec![first];
        while self.accept(",") {
            targets.push(self.suffixed_expr()?);
        }
        self.expect("=")?;
        if targets.iter().any(|t| !matches!(t, Expr::Local(_) | Expr::Global(_) | Expr::Index(..))) {
            return Err(self.error("cannot assign"));
        }
        Ok(Stat::Assign(targets, self.expr_list()?))
    }

    /// A function's parameters and body; a method's first parameter is `self`.
    fn function_body(&mut self, method: bool) -> Result<Function, Error> {
        let first_line = self.line();
        let (params, vararg) = self.parameters(method)?;
        let lines = (first_line, 0);
        let mut function = Function { params, vararg, body: Block::default(), calls: false, compat_arg: None, lines, first_slot: 0, upvalues: 0 };
        self.scopes.open_function(&mut function).map_err(|message| self.error_here(message))?;
        let outer = std::mem::replace(&mut self.calls, false);
        function.body = self.block_contents()?;
        function.lines.1 = self.line();
        self.expect_match("end", "function", first_line)?;
        function.calls = std::mem::replace(&mut self.calls, outer);
        self.scopes.close_function(&mut function);
        Ok(function)
    }

    /// `(a, b, ...)`: the parameter names, and whether the function takes varargs.
    fn parameters(&mut self, method: bool) -> Result<(Vec<Var>, bool), Error> {
        self.expect("(")?;
        let mut params: Vec<Var> = method.then(|| Var { name: "self".into(), slot: 0 }).into_iter().collect();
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
        Ok((params, vararg))
    }
}
