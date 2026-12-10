//! The legacy date lexer: numerals, words resolved against the keyword table, symbols and whitespace.
use super::*;

/// Keyword lookup compares this many lowercased leading characters.
const KEYWORD_PREFIX_LENGTH: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Keyword {
    Month(i64),
    /// Hour offset added after reducing the hour modulo twelve.
    AmPm(i64),
    /// Zone offset in hours.
    Zone(i64),
    TimeSeparator,
    Unknown,
}

const KEYWORDS: &[(&str, Keyword)] = &[
    ("jan", Keyword::Month(1)),
    ("feb", Keyword::Month(2)),
    ("mar", Keyword::Month(3)),
    ("apr", Keyword::Month(4)),
    ("may", Keyword::Month(5)),
    ("jun", Keyword::Month(6)),
    ("jul", Keyword::Month(7)),
    ("aug", Keyword::Month(8)),
    ("sep", Keyword::Month(9)),
    ("oct", Keyword::Month(10)),
    ("nov", Keyword::Month(11)),
    ("dec", Keyword::Month(12)),
    ("am", Keyword::AmPm(0)),
    ("pm", Keyword::AmPm(HOURS_PER_HALF_DAY)),
    ("ut", Keyword::Zone(0)),
    ("utc", Keyword::Zone(0)),
    ("z", Keyword::Zone(0)),
    ("gmt", Keyword::Zone(0)),
    ("cdt", Keyword::Zone(-5)),
    ("cst", Keyword::Zone(-6)),
    ("edt", Keyword::Zone(-4)),
    ("est", Keyword::Zone(-5)),
    ("mdt", Keyword::Zone(-6)),
    ("mst", Keyword::Zone(-7)),
    ("pdt", Keyword::Zone(-7)),
    ("pst", Keyword::Zone(-8)),
    ("t", Keyword::TimeSeparator),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Token {
    Number { value: i64, length: usize },
    Symbol(char),
    Word { keyword: Keyword, length: usize },
    WhiteSpace,
    Unknown,
    End,
}

impl Token {
    pub(super) fn is_sign(self) -> Option<i64> {
        match self {
            Token::Symbol('+') => Some(1),
            Token::Symbol('-') => Some(-1),
            _ => None,
        }
    }
}

fn is_word_char(ch: char) -> bool {
    ch >= 'A' && !is_date_white_space(ch)
}

fn is_date_white_space(ch: char) -> bool {
    ch.is_whitespace() || ch == '\u{feff}'
}

pub(super) struct Tokenizer<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    next: Token,
}

impl<'a> Tokenizer<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        let mut tokenizer = Self {
            chars: text.chars().peekable(),
            next: Token::End,
        };
        tokenizer.next = tokenizer.read();
        tokenizer
    }

    pub(super) fn next(&mut self) -> Token {
        let token = self.next;
        self.next = self.read();
        token
    }

    pub(super) fn peek(&self) -> Token {
        self.next
    }

    pub(super) fn skip_symbol(&mut self, symbol: char) -> bool {
        if self.next == Token::Symbol(symbol) {
            self.next();
            true
        } else {
            false
        }
    }

    fn read(&mut self) -> Token {
        let Some(&ch) = self.chars.peek() else {
            return Token::End;
        };
        if ch.is_ascii_digit() {
            return self.read_number();
        }
        if matches!(ch, ':' | '-' | '+' | '.' | ')') {
            self.chars.next();
            return Token::Symbol(ch);
        }
        if is_word_char(ch) {
            return self.read_word();
        }
        if is_date_white_space(ch) {
            self.skip_white_space();
            return Token::WhiteSpace;
        }
        if ch == '(' {
            self.skip_parenthesized();
            return Token::Unknown;
        }
        self.chars.next();
        Token::Unknown
    }

    fn skip_white_space(&mut self) {
        while self.chars.next_if(|&ch| is_date_white_space(ch)).is_some() {}
    }

    /// Consumes a balanced parenthesized comment, which reads as unknown.
    fn skip_parenthesized(&mut self) {
        let mut balance = 0usize;
        for ch in self.chars.by_ref() {
            match ch {
                '(' => balance += 1,
                ')' => balance -= 1,
                _ => {}
            }
            if balance == 0 {
                break;
            }
        }
    }

    fn read_number(&mut self) -> Token {
        let mut length = 0;
        while self.chars.next_if_eq(&'0').is_some() {
            length += 1;
        }
        let mut value = 0;
        let mut significant = 0;
        while let Some(digit) = self.chars.peek().and_then(|ch| ch.to_digit(DECIMAL_RADIX)) {
            if significant < MAX_SIGNIFICANT_DIGITS {
                value = value * i64::from(DECIMAL_RADIX) + i64::from(digit);
            }
            significant += 1;
            length += 1;
            self.chars.next();
        }
        Token::Number { value, length }
    }

    fn read_word(&mut self) -> Token {
        let mut prefix = String::new();
        let mut length = 0;
        while let Some(ch) = self.chars.next_if(|&ch| is_word_char(ch)) {
            if length < KEYWORD_PREFIX_LENGTH {
                prefix.push(ch.to_ascii_lowercase());
            }
            length += 1;
        }
        let keyword = KEYWORDS
            .iter()
            .find(|(name, keyword)| {
                *name == prefix
                    && (length <= KEYWORD_PREFIX_LENGTH || matches!(keyword, Keyword::Month(_)))
            })
            .map_or(Keyword::Unknown, |&(_, keyword)| keyword);
        Token::Word { keyword, length }
    }
}
