//! Building Rust token trees directly: identifiers, punctuation, literals and groups, never text.

use proc_macro2::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};

/// A token sequence under construction.
#[derive(Default, Clone)]
pub struct T(pub Vec<TokenTree>);

pub fn t() -> T {
    T::default()
}

impl T {
    pub fn id(mut self, s: &str) -> T {
        self.0.push(Ident::new(s, Span::call_site()).into());
        self
    }

    /// Punctuation: the characters of `s` joined into one operator (`::`, `->`, `?`, ...).
    pub fn p(mut self, s: &str) -> T {
        let n = s.chars().count();
        for (i, c) in s.chars().enumerate() {
            self.0.push(Punct::new(c, if i + 1 < n { Spacing::Joint } else { Spacing::Alone }).into());
        }
        self
    }

    /// A path: identifiers joined by `::`.
    pub fn path(mut self, segments: &[&str]) -> T {
        for (i, s) in segments.iter().enumerate() {
            if i > 0 {
                self = self.p("::");
            }
            self = self.id(s);
        }
        self
    }

    /// A loop label (`'name`).
    pub fn label(mut self, name: &str) -> T {
        self.0.push(Punct::new('\'', Spacing::Joint).into());
        self.id(name)
    }

    pub fn lit(mut self, l: Literal) -> T {
        self.0.push(l.into());
        self
    }

    pub fn int(self, i: i64) -> T {
        self.lit(Literal::i64_suffixed(i))
    }

    pub fn usize(self, i: usize) -> T {
        self.lit(Literal::usize_suffixed(i))
    }

    pub fn group(mut self, d: Delimiter, inner: T) -> T {
        self.0.push(Group::new(d, inner.into()).into());
        self
    }

    pub fn paren(self, inner: T) -> T {
        self.group(Delimiter::Parenthesis, inner)
    }

    pub fn brace(self, inner: T) -> T {
        self.group(Delimiter::Brace, inner)
    }

    pub fn bracket(self, inner: T) -> T {
        self.group(Delimiter::Bracket, inner)
    }

    /// The number of token trees, groups' contents included.
    pub fn size(&self) -> usize {
        self.0.iter().map(|tt| match tt {
            TokenTree::Group(g) => 1 + T(g.stream().into_iter().collect()).size(),
            _ => 1,
        }).sum()
    }

    pub fn add(mut self, other: T) -> T {
        self.0.extend(other.0);
        self
    }

    /// `items` separated by commas.
    pub fn commas(mut self, items: impl IntoIterator<Item = T>) -> T {
        for (i, item) in items.into_iter().enumerate() {
            if i > 0 {
                self = self.p(",");
            }
            self = self.add(item);
        }
        self
    }
}

impl From<T> for TokenStream {
    fn from(t: T) -> TokenStream {
        t.0.into_iter().collect()
    }
}

/// `name(args...)` after `path`.
pub fn call(path: &[&str], args: impl IntoIterator<Item = T>) -> T {
    t().path(path).paren(t().commas(args))
}

/// A runtime helper call `rt::name(vm, args...)`.
pub fn rt(name: &str, args: impl IntoIterator<Item = T>) -> T {
    call(&["rt", name], std::iter::once(t().id("vm")).chain(args))
}

/// `Value::NAME` for a constant value.
pub fn value(name: &str) -> T {
    t().path(&["Value", name])
}

pub fn ident(name: &str) -> T {
    t().id(name)
}

/// `e?`.
pub fn tried(e: T) -> T {
    e.p("?")
}

/// `{ stmts... tail }`.
pub fn block(stmts: T, tail: T) -> T {
    t().brace(stmts.add(tail))
}

/// `let name = e;`.
pub fn let_(name: &str, e: T) -> T {
    t().id("let").id(name).p("=").add(e).p(";")
}

/// `let mut name = e;`.
pub fn let_mut(name: &str, e: T) -> T {
    t().id("let").id("mut").id(name).p("=").add(e).p(";")
}
