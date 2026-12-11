//! Recursive-descent and Pratt parser for Lua 5.4.

mod expr;
mod stmt;

use crate::ast::{Block, Span};
use crate::lexer::{Keyword, Punct, Token, TokenKind, tokenize};

/// Parses a complete Lua 5.4 chunk from raw source bytes.
pub fn parse_chunk(input: &[u8]) -> Result<Block, String> {
    let tokens = tokenize(input)?;
    let mut parser = Parser { tokens, pos: 0 };
    let block = parser.parse_block()?;
    parser.expect_eof()?;
    Ok(block)
}

pub(super) struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub(super) fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().expect("lexer emits EOF token"))
    }

    pub(super) fn peek_at(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.pos + offset)
    }

    pub(super) fn span(&self) -> Span {
        self.peek().span
    }

    pub(super) fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if !matches!(tok.kind, TokenKind::Eof) {
            self.pos += 1;
        }
        tok
    }

    pub(super) fn at_keyword(&self, kw: Keyword) -> bool {
        matches!(self.peek().kind, TokenKind::Keyword(k) if k == kw)
    }

    pub(super) fn at_punct(&self, p: Punct) -> bool {
        matches!(self.peek().kind, TokenKind::Punct(q) if q == p)
    }

    pub(super) fn eat_keyword(&mut self, kw: Keyword) -> bool {
        if self.at_keyword(kw) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    pub(super) fn eat_punct(&mut self, p: Punct) -> bool {
        if self.at_punct(p) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    pub(super) fn expect_keyword(&mut self, kw: Keyword, what: &str) -> Result<Span, String> {
        if self.at_keyword(kw) {
            let s = self.span();
            self.pos += 1;
            Ok(s)
        } else {
            Err(self.error_here(&format!("expected {what}")))
        }
    }

    pub(super) fn expect_punct(&mut self, p: Punct, what: &str) -> Result<Span, String> {
        if self.at_punct(p) {
            let s = self.span();
            self.pos += 1;
            Ok(s)
        } else {
            Err(self.error_here(&format!("expected {what}")))
        }
    }

    pub(super) fn expect_ident(&mut self) -> Result<(String, Span), String> {
        let span = self.span();
        match &self.peek().kind {
            TokenKind::Ident(name) => {
                let name = name.clone();
                self.pos += 1;
                Ok((name, span))
            }
            _ => Err(self.error_here("expected identifier")),
        }
    }

    pub(super) fn expect_eof(&self) -> Result<(), String> {
        if matches!(self.peek().kind, TokenKind::Eof) {
            Ok(())
        } else {
            Err(self.error_here("unexpected token near end of chunk"))
        }
    }

    pub(super) fn at_block_end(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Eof
                | TokenKind::Keyword(
                    Keyword::End | Keyword::Else | Keyword::Elseif | Keyword::Until
                )
        )
    }

    pub(super) fn error_here(&self, msg: &str) -> String {
        let tok = self.peek();
        format!("{}:{}: {msg}", tok.span.line, tok.span.col)
    }
}
