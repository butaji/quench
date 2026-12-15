//! Pratt expression, postfix suffix, call argument, and table literal parsing for Lua 5.4.

use super::Parser;
use crate::error::{LuaError, LuaErrorKind};
use crate::ast::{BinOp, CallExpr, Expr, TableField, UnOp};
use crate::lexer::{Keyword, Punct, TokenKind};

const UNARY_PREC: u8 = 11;

impl Parser {
    pub(super) fn parse_expr(&mut self) -> Result<Expr, LuaError> {
        self.parse_subexpr(1)
    }

    pub(super) fn parse_expr_list(&mut self) -> Result<Vec<Expr>, LuaError> {
        let mut list = vec![self.parse_expr()?];
        while self.eat_punct(Punct::Comma) {
            list.push(self.parse_expr()?);
        }
        Ok(list)
    }

    fn parse_subexpr(&mut self, min_prec: u8) -> Result<Expr, LuaError> {
        let mut left = if let Some(unop) = self.peek_unop() {
            let span = self.advance().span;
            let operand = self.parse_subexpr(UNARY_PREC)?;
            Expr::Unary {
                op: unop,
                expr: Box::new(operand),
                span,
            }
        } else {
            self.parse_simple_expr()?
        };
        while let Some((op, left_prec, right_prec)) = self.peek_binop() {
            if left_prec < min_prec {
                break;
            }
            let span = self.advance().span;
            let right = self.parse_subexpr(right_prec)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                span,
            };
        }
        Ok(left)
    }

    fn parse_simple_expr(&mut self) -> Result<Expr, LuaError> {
        let span = self.span();
        match self.peek().kind.clone() {
            TokenKind::Keyword(Keyword::Nil) => {
                self.advance();
                Ok(Expr::Nil(span))
            }
            TokenKind::Keyword(Keyword::True) => {
                self.advance();
                Ok(Expr::Bool(true, span))
            }
            TokenKind::Keyword(Keyword::False) => {
                self.advance();
                Ok(Expr::Bool(false, span))
            }
            TokenKind::Int(v) => {
                self.advance();
                Ok(Expr::Int(v, span))
            }
            TokenKind::Float(v) => {
                self.advance();
                Ok(Expr::Float(v, span))
            }
            TokenKind::Str(s) => {
                self.advance();
                Ok(Expr::Str(s, span))
            }
            TokenKind::Punct(Punct::Dots) => {
                self.advance();
                Ok(Expr::Vararg(span))
            }
            TokenKind::Punct(Punct::LBrace) => self.parse_table_ctor(),
            TokenKind::Keyword(Keyword::Function) => {
                self.advance();
                Ok(Expr::Function(self.parse_func_body()?))
            }
            TokenKind::Ident(..)
            | TokenKind::Keyword(..)
            | TokenKind::Punct(..)
            | TokenKind::Eof => self.parse_suffixed_expr(),
        }
    }

    pub(super) fn parse_suffixed_expr(&mut self) -> Result<Expr, LuaError> {
        let mut expr = self.parse_primary_expr()?;
        loop {
            match self.step_suffixed_expr(expr)? {
                Ok(next) => expr = next,
                Err(done) => return Ok(done),
            }
        }
    }

    fn step_suffixed_expr(&mut self, expr: Expr) -> Result<Result<Expr, Expr>, LuaError> {
        let span = self.span();
        if self.eat_punct(Punct::Dot) {
            let (key, _) = self.expect_ident()?;
            return Ok(Ok(Expr::Field {
                table: Box::new(expr),
                key,
                span,
            }));
        }
        if self.eat_punct(Punct::LBracket) {
            let key = self.parse_expr()?;
            self.expect_punct(Punct::RBracket)?;
            return Ok(Ok(Expr::Index {
                table: Box::new(expr),
                key: Box::new(key),
                span,
            }));
        }
        if self.eat_punct(Punct::Colon) {
            let (method, _) = self.expect_ident()?;
            let args = self.parse_call_args()?;
            return Ok(Ok(Expr::Call(CallExpr {
                callee: Box::new(expr),
                method: Some(method),
                args,
                span,
            })));
        }
        if self.at_call_arg_start() {
            let args = self.parse_call_args()?;
            return Ok(Ok(Expr::Call(CallExpr {
                callee: Box::new(expr),
                method: None,
                args,
                span,
            })));
        }
        Ok(Err(expr))
    }

    fn parse_primary_expr(&mut self) -> Result<Expr, LuaError> {
        let span = self.span();
        if self.eat_punct(Punct::LParen) {
            let inner = self.parse_expr()?;
            self.expect_punct(Punct::RParen)?;
            return Ok(Expr::Paren(Box::new(inner), span));
        }
        let (name, span) = self.expect_ident()?;
        Ok(Expr::Name(name, span))
    }

    fn at_call_arg_start(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Punct(Punct::LParen | Punct::LBrace) | TokenKind::Str(_)
        )
    }

    fn parse_call_args(&mut self) -> Result<Vec<Expr>, LuaError> {
        match self.peek().kind.clone() {
            TokenKind::Punct(Punct::LParen) => {
                self.advance();
                let args = if self.at_punct(Punct::RParen) {
                    Vec::new()
                } else {
                    self.parse_expr_list()?
                };
                self.expect_punct(Punct::RParen)?;
                Ok(args)
            }
            TokenKind::Punct(Punct::LBrace) => Ok(vec![self.parse_table_ctor()?]),
            TokenKind::Str(bytes) => {
                let span = self.advance().span;
                Ok(vec![Expr::Str(bytes, span)])
            }
            TokenKind::Ident(..)
            | TokenKind::Keyword(..)
            | TokenKind::Int(..)
            | TokenKind::Float(..)
            | TokenKind::Punct(..)
            | TokenKind::Eof => Err(self.error_here(LuaErrorKind::ExpectedFunctionArgs)),
        }
    }

    fn parse_table_ctor(&mut self) -> Result<Expr, LuaError> {
        let span = self.expect_punct(Punct::LBrace)?;
        let mut fields = Vec::new();
        while !self.at_punct(Punct::RBrace) {
            fields.push(self.parse_table_field()?);
            if !self.eat_punct(Punct::Comma) && !self.eat_punct(Punct::Semi) {
                break;
            }
        }
        self.expect_punct(Punct::RBrace)?;
        Ok(Expr::Table { fields, span })
    }

    fn parse_table_field(&mut self) -> Result<TableField, LuaError> {
        if self.eat_punct(Punct::LBracket) {
            let key = self.parse_expr()?;
            self.expect_punct(Punct::RBracket)?;
            self.expect_punct(Punct::Assign)?;
            let val = self.parse_expr()?;
            return Ok(TableField::Indexed(key, val));
        }
        if matches!(self.peek().kind, TokenKind::Ident(_))
            && matches!(
                self.peek_at(1).map(|t| &t.kind),
                Some(TokenKind::Punct(Punct::Assign))
            )
        {
            let (name, _) = self.expect_ident()?;
            self.expect_punct(Punct::Assign)?;
            let val = self.parse_expr()?;
            return Ok(TableField::Named(name, val));
        }
        Ok(TableField::Positional(self.parse_expr()?))
    }

    fn peek_unop(&self) -> Option<UnOp> {
        Some(match self.peek().kind {
            TokenKind::Punct(Punct::Minus) => UnOp::Neg,
            TokenKind::Keyword(Keyword::Not) => UnOp::Not,
            TokenKind::Punct(Punct::Hash) => UnOp::Len,
            TokenKind::Punct(Punct::Tilde) => UnOp::BitNot,
            TokenKind::Ident(..)
            | TokenKind::Int(..)
            | TokenKind::Float(..)
            | TokenKind::Str(..)
            | TokenKind::Keyword(..)
            | TokenKind::Punct(..)
            | TokenKind::Eof => return None,
        })
    }

    fn peek_binop(&self) -> Option<(BinOp, u8, u8)> {
        match self.peek().kind {
            TokenKind::Keyword(Keyword::Or) => Some((BinOp::Or, PREC_OR.0, PREC_OR.1)),
            TokenKind::Keyword(Keyword::And) => Some((BinOp::And, PREC_AND.0, PREC_AND.1)),
            TokenKind::Punct(p) => PUNCT_BINOPS
                .iter()
                .find(|&&(tok, _, _)| tok == p)
                .map(|&(_, op, (l, r))| (op, l, r)),
            TokenKind::Ident(..)
            | TokenKind::Int(..)
            | TokenKind::Float(..)
            | TokenKind::Str(..)
            | TokenKind::Keyword(..)
            | TokenKind::Eof => None,
        }
    }
}

const PREC_OR: (u8, u8) = (1, 2);
const PREC_AND: (u8, u8) = (2, 3);
const PREC_CMP: (u8, u8) = (3, 4);
const PREC_BOR: (u8, u8) = (4, 5);
const PREC_BXOR: (u8, u8) = (5, 6);
const PREC_BAND: (u8, u8) = (6, 7);
const PREC_SHIFT: (u8, u8) = (7, 8);
const PREC_CONCAT: (u8, u8) = (8, 8);
const PREC_ADD: (u8, u8) = (9, 10);
const PREC_MUL: (u8, u8) = (10, 11);
const PREC_POW: (u8, u8) = (12, 12);

const PUNCT_BINOPS: &[(Punct, BinOp, (u8, u8))] = &[
    (Punct::Lt, BinOp::Lt, PREC_CMP),
    (Punct::Gt, BinOp::Gt, PREC_CMP),
    (Punct::Le, BinOp::Le, PREC_CMP),
    (Punct::Ge, BinOp::Ge, PREC_CMP),
    (Punct::Ne, BinOp::Ne, PREC_CMP),
    (Punct::Eq, BinOp::Eq, PREC_CMP),
    (Punct::Pipe, BinOp::Bor, PREC_BOR),
    (Punct::Tilde, BinOp::Bxor, PREC_BXOR),
    (Punct::Amp, BinOp::Band, PREC_BAND),
    (Punct::Shl, BinOp::Shl, PREC_SHIFT),
    (Punct::Shr, BinOp::Shr, PREC_SHIFT),
    (Punct::Concat, BinOp::Concat, PREC_CONCAT),
    (Punct::Plus, BinOp::Add, PREC_ADD),
    (Punct::Minus, BinOp::Sub, PREC_ADD),
    (Punct::Star, BinOp::Mul, PREC_MUL),
    (Punct::Slash, BinOp::Div, PREC_MUL),
    (Punct::Idiv, BinOp::IDiv, PREC_MUL),
    (Punct::Percent, BinOp::Mod, PREC_MUL),
    (Punct::Caret, BinOp::Pow, PREC_POW),
];
