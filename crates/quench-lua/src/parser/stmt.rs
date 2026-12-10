//! Statement parsing for Lua 5.4 blocks, loops, functions, declarations, and labels.

use super::Parser;
use crate::ast::{Block, Expr, FuncBody, LValue, LocalAttr, Stmt};
use crate::lexer::{Keyword, Punct, TokenKind};

impl Parser {
    pub(super) fn parse_block(&mut self) -> Result<Block, String> {
        let mut stmts = Vec::new();
        while !self.at_block_end() {
            if self.eat_punct(Punct::Semi) {
                continue;
            }
            if self.at_keyword(Keyword::Return) {
                stmts.push(self.parse_return_stmt()?);
                self.eat_punct(Punct::Semi);
                break;
            }
            stmts.push(self.parse_stmt()?);
        }
        Ok(Block { stmts })
    }

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        match self.peek().kind.clone() {
            TokenKind::Punct(Punct::DoubleColon) => self.parse_label_stmt(),
            TokenKind::Keyword(kw) => self.parse_keyword_stmt(kw),
            _ => self.parse_expr_or_assign_stmt(),
        }
    }

    fn parse_keyword_stmt(&mut self, kw: Keyword) -> Result<Stmt, String> {
        match kw {
            Keyword::Do => {
                self.advance();
                let body = self.parse_block()?;
                self.expect_keyword(Keyword::End, "'end'")?;
                Ok(Stmt::Do { body })
            }
            Keyword::While => self.parse_while_stmt(),
            Keyword::Repeat => self.parse_repeat_stmt(),
            Keyword::If => self.parse_if_stmt(),
            Keyword::For => self.parse_for_stmt(),
            Keyword::Function => self.parse_func_decl_stmt(),
            Keyword::Local => self.parse_local_stmt(),
            Keyword::Break => Ok(Stmt::Break(self.advance().span)),
            Keyword::Goto => {
                self.advance();
                let (name, span) = self.expect_ident()?;
                Ok(Stmt::Goto { name, span })
            }
            _ => Err(self.error_here("unexpected keyword in statement")),
        }
    }

    fn parse_label_stmt(&mut self) -> Result<Stmt, String> {
        self.expect_punct(Punct::DoubleColon, "'::'")?;
        let (name, span) = self.expect_ident()?;
        self.expect_punct(Punct::DoubleColon, "'::'")?;
        Ok(Stmt::Label { name, span })
    }

    fn parse_return_stmt(&mut self) -> Result<Stmt, String> {
        let span = self.expect_keyword(Keyword::Return, "'return'")?;
        let mut values = Vec::new();
        if !self.at_block_end() && !self.at_punct(Punct::Semi) {
            values = self.parse_expr_list()?;
        }
        Ok(Stmt::Return { values, span })
    }

    fn parse_while_stmt(&mut self) -> Result<Stmt, String> {
        self.advance();
        let cond = self.parse_expr()?;
        self.expect_keyword(Keyword::Do, "'do'")?;
        let body = self.parse_block()?;
        self.expect_keyword(Keyword::End, "'end'")?;
        Ok(Stmt::While { cond, body })
    }

    fn parse_repeat_stmt(&mut self) -> Result<Stmt, String> {
        self.advance();
        let body = self.parse_block()?;
        self.expect_keyword(Keyword::Until, "'until'")?;
        let cond = self.parse_expr()?;
        Ok(Stmt::Repeat { body, cond })
    }

    fn parse_if_stmt(&mut self) -> Result<Stmt, String> {
        self.advance();
        let mut branches = Vec::new();
        loop {
            let cond = self.parse_expr()?;
            self.expect_keyword(Keyword::Then, "'then'")?;
            let body = self.parse_block()?;
            branches.push((cond, body));
            if !self.eat_keyword(Keyword::Elseif) {
                break;
            }
        }
        let else_block = if self.eat_keyword(Keyword::Else) {
            Some(self.parse_block()?)
        } else {
            None
        };
        self.expect_keyword(Keyword::End, "'end'")?;
        Ok(Stmt::If {
            branches,
            else_block,
        })
    }

    fn parse_for_stmt(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let (first, _) = self.expect_ident()?;
        if self.eat_punct(Punct::Assign) {
            let start = self.parse_expr()?;
            self.expect_punct(Punct::Comma, "','")?;
            let stop = self.parse_expr()?;
            let step = if self.eat_punct(Punct::Comma) {
                Some(self.parse_expr()?)
            } else {
                None
            };
            self.expect_keyword(Keyword::Do, "'do'")?;
            let body = self.parse_block()?;
            self.expect_keyword(Keyword::End, "'end'")?;
            return Ok(Stmt::ForNum {
                var: first,
                start,
                stop,
                step,
                body,
                span,
            });
        }
        let mut vars = vec![first];
        while self.eat_punct(Punct::Comma) {
            vars.push(self.expect_ident()?.0);
        }
        self.expect_keyword(Keyword::In, "'in'")?;
        let iters = self.parse_expr_list()?;
        self.expect_keyword(Keyword::Do, "'do'")?;
        let body = self.parse_block()?;
        self.expect_keyword(Keyword::End, "'end'")?;
        Ok(Stmt::ForIn {
            vars,
            iters,
            body,
            span,
        })
    }

    fn parse_func_decl_stmt(&mut self) -> Result<Stmt, String> {
        self.advance();
        let mut path = vec![self.expect_ident()?.0];
        while self.eat_punct(Punct::Dot) {
            path.push(self.expect_ident()?.0);
        }
        let method = if self.eat_punct(Punct::Colon) {
            Some(self.expect_ident()?.0)
        } else {
            None
        };
        let func = self.parse_func_body()?;
        Ok(Stmt::FuncDecl { path, method, func })
    }

    fn parse_local_stmt(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        if self.eat_keyword(Keyword::Function) {
            let (name, _) = self.expect_ident()?;
            let func = self.parse_func_body()?;
            return Ok(Stmt::LocalFunc { name, func });
        }
        let mut names = Vec::new();
        loop {
            let (name, _) = self.expect_ident()?;
            let attr = self.parse_local_attr()?;
            names.push((name, attr));
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        let values = if self.eat_punct(Punct::Assign) {
            self.parse_expr_list()?
        } else {
            Vec::new()
        };
        Ok(Stmt::Local {
            names,
            values,
            span,
        })
    }

    fn parse_local_attr(&mut self) -> Result<LocalAttr, String> {
        if !self.eat_punct(Punct::Lt) {
            return Ok(LocalAttr::None);
        }
        let (attr, _) = self.expect_ident()?;
        self.expect_punct(Punct::Gt, "'>'")?;
        match attr.as_str() {
            "const" => Ok(LocalAttr::Const),
            "close" => Ok(LocalAttr::Close),
            _ => Err(self.error_here(&format!("unknown attribute '{attr}'"))),
        }
    }

    pub(super) fn parse_func_body(&mut self) -> Result<FuncBody, String> {
        let span = self.expect_punct(Punct::LParen, "'('")?;
        let mut params = Vec::new();
        let mut variadic = false;
        if !self.at_punct(Punct::RParen) {
            loop {
                if self.eat_punct(Punct::Dots) {
                    variadic = true;
                    break;
                }
                params.push(self.expect_ident()?.0);
                if !self.eat_punct(Punct::Comma) {
                    break;
                }
            }
        }
        self.expect_punct(Punct::RParen, "')'")?;
        let body = self.parse_block()?;
        self.expect_keyword(Keyword::End, "'end'")?;
        Ok(FuncBody {
            params,
            variadic,
            body,
            span,
        })
    }

    fn parse_expr_or_assign_stmt(&mut self) -> Result<Stmt, String> {
        let span = self.span();
        let first = self.parse_suffixed_expr()?;
        if !self.at_punct(Punct::Assign) && !self.at_punct(Punct::Comma) {
            return match first {
                Expr::Call(call) => Ok(Stmt::Call(call)),
                _ => Err(self.error_here("syntax error: unexpected expression")),
            };
        }
        let mut targets = vec![self.expr_to_lvalue(first)?];
        while self.eat_punct(Punct::Comma) {
            let next = self.parse_suffixed_expr()?;
            targets.push(self.expr_to_lvalue(next)?);
        }
        self.expect_punct(Punct::Assign, "'='")?;
        let values = self.parse_expr_list()?;
        Ok(Stmt::Assign {
            targets,
            values,
            span,
        })
    }

    fn expr_to_lvalue(&self, expr: Expr) -> Result<LValue, String> {
        match expr {
            Expr::Name(name, span) => Ok(LValue::Name { name, span }),
            Expr::Field { table, key, span } => Ok(LValue::Field {
                table: *table,
                key,
                span,
            }),
            Expr::Index { table, key, span } => Ok(LValue::Index {
                table: *table,
                key: *key,
                span,
            }),
            _ => Err(self.error_here("syntax error: invalid assignment target")),
        }
    }
}
