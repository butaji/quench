//! Expressions by precedence climbing over Lua's priority table (`lparser.c`, `priority`).

use super::Parser;
use crate::ast::{BinOp, Expr, Field, UnOp};
use crate::lex::Tok;
use crate::Error;

/// Binary operators with their left and right priorities; right-associative ones bind
/// tighter on the left.
const BINARY: [(&str, BinOp, u8, u8); 21] = [
    ("or", BinOp::Or, 1, 1),
    ("and", BinOp::And, 2, 2),
    ("<", BinOp::Lt, 3, 3),
    (">", BinOp::Gt, 3, 3),
    ("<=", BinOp::Le, 3, 3),
    (">=", BinOp::Ge, 3, 3),
    ("~=", BinOp::Ne, 3, 3),
    ("==", BinOp::Eq, 3, 3),
    ("|", BinOp::BOr, 4, 4),
    ("~", BinOp::BXor, 5, 5),
    ("&", BinOp::BAnd, 6, 6),
    ("<<", BinOp::Shl, 7, 7),
    (">>", BinOp::Shr, 7, 7),
    ("..", BinOp::Concat, 9, 8),
    ("+", BinOp::Add, 10, 10),
    ("-", BinOp::Sub, 10, 10),
    ("*", BinOp::Mul, 11, 11),
    ("/", BinOp::Div, 11, 11),
    ("//", BinOp::IDiv, 11, 11),
    ("%", BinOp::Mod, 11, 11),
    ("^", BinOp::Pow, 14, 13),
];

/// The priority of unary operators: above every binary one but `^`.
const UNARY_PRIORITY: u8 = 12;

impl Parser<'_> {
    pub(super) fn expr_list(&mut self) -> Result<Vec<Expr>, Error> {
        let mut exprs = vec![self.expr()?];
        while self.accept(",") {
            exprs.push(self.expr()?);
        }
        Ok(exprs)
    }

    pub(super) fn expr(&mut self) -> Result<Expr, Error> {
        self.sub_expr(0)
    }

    fn binary_op(&self) -> Option<(BinOp, u8, u8)> {
        let Tok::Sym(sym) = self.tok() else { return None };
        BINARY.iter().find(|row| row.0 == *sym).map(|row| (row.1, row.2, row.3))
    }

    fn unary_op(&self) -> Option<UnOp> {
        let Tok::Sym(sym) = self.tok() else { return None };
        match *sym {
            "-" => Some(UnOp::Neg),
            "not" => Some(UnOp::Not),
            "#" => Some(UnOp::Len),
            "~" => Some(UnOp::BNot),
            _ => None,
        }
    }

    fn sub_expr(&mut self, limit: u8) -> Result<Expr, Error> {
        self.enter_level()?;
        let mut left = match self.unary_op() {
            Some(op) => {
                self.pos += 1;
                let operand = self.sub_expr(UNARY_PRIORITY)?;
                fold_unary(op, operand)
            }
            None => self.simple_expr()?,
        };
        while let Some((op, left_priority, right_priority)) = self.binary_op() {
            if left_priority <= limit {
                break;
            }
            self.pos += 1;
            let right = self.sub_expr(right_priority)?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        self.depth -= 1;
        Ok(left)
    }

    fn simple_expr(&mut self) -> Result<Expr, Error> {
        let expr = match self.tok().clone() {
            Tok::Num(n) => Expr::Num(n),
            Tok::Str(s) => Expr::Str(s),
            Tok::Sym("nil") => Expr::Nil,
            Tok::Sym("true") => Expr::True,
            Tok::Sym("false") => Expr::False,
            Tok::Sym("...") => {
                self.scopes.vararg();
                Expr::Vararg
            }
            Tok::Sym("{") => return self.table(),
            Tok::Sym("function") => {
                self.pos += 1;
                return Ok(Expr::Function(Box::new(self.function_body(false)?)));
            }
            _ => return self.suffixed_expr(),
        };
        self.pos += 1;
        Ok(expr)
    }

    fn primary_expr(&mut self) -> Result<Expr, Error> {
        let line = self.line();
        if self.accept("(") {
            let inner = self.expr()?;
            self.expect_match(")", "(", line)?;
            return Ok(Expr::Paren(Box::new(inner)));
        }
        match self.tok() {
            Tok::Name(_) => {
                let name = self.name()?;
                self.resolve(name)
            }
            _ => Err(self.error("unexpected symbol")),
        }
    }

    pub(super) fn suffixed_expr(&mut self) -> Result<Expr, Error> {
        let mut expr = self.primary_expr()?;
        loop {
            expr = match self.tok() {
                Tok::Sym(".") => {
                    self.pos += 1;
                    let key = Expr::Str(self.name()?.into_bytes());
                    Expr::Index(Box::new(expr), Box::new(key))
                }
                Tok::Sym("[") => {
                    self.pos += 1;
                    let key = self.expr()?;
                    self.expect("]")?;
                    Expr::Index(Box::new(expr), Box::new(key))
                }
                Tok::Sym(":") => {
                    self.pos += 1;
                    let name = self.name()?;
                    let args = self.call_args()?;
                    Expr::Method(Box::new(expr), name, args)
                }
                Tok::Sym("(") if self.line() != self.tokens[self.pos - 1].line => {
                    return Err(self.error("ambiguous syntax (function call x new statement)"));
                }
                Tok::Sym("(" | "{") | Tok::Str(_) => Expr::Call(Box::new(expr), self.call_args()?),
                _ => return Ok(expr),
            };
        }
    }

    fn call_args(&mut self) -> Result<Vec<Expr>, Error> {
        self.calls = true;
        match self.tok().clone() {
            Tok::Str(s) => {
                self.pos += 1;
                Ok(vec![Expr::Str(s)])
            }
            Tok::Sym("{") => Ok(vec![self.table()?]),
            _ => {
                let line = self.line();
                self.expect("(")?;
                if self.accept(")") {
                    return Ok(Vec::new());
                }
                let args = self.expr_list()?;
                self.expect_match(")", "(", line)?;
                Ok(args)
            }
        }
    }

    fn table(&mut self) -> Result<Expr, Error> {
        let line = self.line();
        self.expect("{")?;
        let mut fields = Vec::new();
        while !self.is("}") {
            fields.push(self.field()?);
            if !self.accept(",") && !self.accept(";") {
                break;
            }
        }
        self.expect_match("}", "{", line)?;
        Ok(Expr::Table(fields))
    }

    fn field(&mut self) -> Result<Field, Error> {
        if self.accept("[") {
            let key = self.expr()?;
            self.expect("]")?;
            self.expect("=")?;
            return Ok(Field::Named(key, self.expr()?));
        }
        let named = matches!(self.tok(), Tok::Name(_))
            && matches!(self.tokens[self.pos + 1].tok, Tok::Sym("="));
        if named {
            let key = Expr::Str(self.name()?.into_bytes());
            self.pos += 1;
            return Ok(Field::Named(key, self.expr()?));
        }
        Ok(Field::Positional(self.expr()?))
    }
}

/// Numeric negation of a literal is the literal of the negation (`lcode.c`, `constfolding`).
fn fold_unary(op: UnOp, operand: Expr) -> Expr {
    match (op, operand) {
        (UnOp::Neg, Expr::Num(n)) => Expr::Num(-n),
        (op, operand) => Expr::Unary(op, Box::new(operand)),
    }
}
