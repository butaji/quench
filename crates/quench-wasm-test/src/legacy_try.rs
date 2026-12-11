//! Unfold folded legacy `(try (do …) (catch …))` so wast 247 can parse it.

use std::borrow::Cow;

pub(crate) fn unfold_if_legacy<'a>(filename: &str, source: &'a str) -> Cow<'a, str> {
    let path = filename.replace('\\', "/");
    if !path.contains("legacy/") {
        return Cow::Borrowed(source);
    }
    match unfold_source(source) {
        Some(out) => Cow::Owned(out),
        None => Cow::Borrowed(source),
    }
}

fn unfold_source(source: &str) -> Option<String> {
    let items = parse_file(source)?;
    Some(
        items
            .into_iter()
            .map(|s| print_sexp(&rewrite(s)))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

#[derive(Clone, Debug)]
enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

/// The atom naming a list's head, if the list starts with one.
fn head_atom(items: &[Sexp]) -> Option<&str> {
    match items.first() {
        Some(Sexp::Atom(a)) => Some(a.as_str()),
        _ => None,
    }
}

fn rewrite(s: Sexp) -> Sexp {
    match s {
        Sexp::Atom(a) => Sexp::Atom(a),
        Sexp::List(items) => Sexp::List(rewrite_seq(items)),
    }
}

fn rewrite_seq(items: Vec<Sexp>) -> Vec<Sexp> {
    let mut out = Vec::new();
    for item in items {
        match item {
            Sexp::List(inner) if head_atom(&inner) == Some("try") => {
                let inner = rewrite_seq(inner);
                out.extend(unfold_try(inner));
            }
            Sexp::List(inner) => out.push(Sexp::List(rewrite_seq(inner))),
            atom => out.push(atom),
        }
    }
    out
}

/// The clauses of one folded `try`, split out of its body.
#[derive(Default)]
struct TryParts {
    prefix: Vec<Sexp>,
    do_body: Vec<Sexp>,
    catches: Vec<Vec<Sexp>>,
    catch_all: Option<Vec<Sexp>>,
    delegate: Option<Vec<Sexp>>,
}

impl TryParts {
    fn absorb(&mut self, item: Sexp) {
        match item {
            Sexp::List(inner) if head_atom(&inner) == Some("do") => {
                self.do_body = rewrite_seq(inner[1..].to_vec());
            }
            Sexp::List(inner) if head_atom(&inner) == Some("catch") => {
                self.catches.push(rewrite_seq(inner[1..].to_vec()));
            }
            Sexp::List(inner) if head_atom(&inner) == Some("catch_all") => {
                self.catch_all = Some(rewrite_seq(inner[1..].to_vec()));
            }
            Sexp::List(inner) if head_atom(&inner) == Some("delegate") => {
                self.delegate = Some(rewrite_seq(inner[1..].to_vec()));
            }
            other => self.prefix.push(other),
        }
    }

    fn emit(self) -> Vec<Sexp> {
        let mut out = vec![Sexp::Atom("try".into())];
        out.extend(self.prefix);
        out.extend(self.do_body);
        if let Some(del) = self.delegate {
            out.push(Sexp::Atom("delegate".into()));
            out.extend(del);
            return out;
        }
        for catch in self.catches {
            out.push(Sexp::Atom("catch".into()));
            out.extend(catch);
        }
        if let Some(body) = self.catch_all {
            out.push(Sexp::Atom("catch_all".into()));
            out.extend(body);
        }
        out.push(Sexp::Atom("end".into()));
        out
    }
}

fn unfold_try(items: Vec<Sexp>) -> Vec<Sexp> {
    let mut parts = TryParts::default();
    for item in items.into_iter().skip(1) {
        parts.absorb(item);
    }
    parts.emit()
}

fn print_sexp(s: &Sexp) -> String {
    match s {
        Sexp::Atom(a) => a.clone(),
        Sexp::List(items) => {
            let inner = items.iter().map(print_sexp).collect::<Vec<_>>().join(" ");
            format!("({inner})")
        }
    }
}

fn parse_file(src: &str) -> Option<Vec<Sexp>> {
    let mut p = Parser {
        src,
        i: 0,
        len: src.len(),
    };
    let mut items = Vec::new();
    loop {
        p.skip_ws_and_comments();
        if p.i >= p.len {
            break;
        }
        items.push(p.parse_sexp()?);
    }
    Some(items)
}

struct Parser<'a> {
    src: &'a str,
    i: usize,
    len: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws_and_comments(&mut self) {
        loop {
            self.skip_whitespace();
            if !self.skip_line_comment() && !self.skip_block_comment() {
                break;
            }
        }
    }

    fn at_pair(&self, first: u8, second: u8) -> bool {
        let bytes = self.src.as_bytes();
        self.i + 1 < self.len && bytes[self.i] == first && bytes[self.i + 1] == second
    }

    fn skip_whitespace(&mut self) {
        let bytes = self.src.as_bytes();
        while self.i < self.len && bytes[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn skip_line_comment(&mut self) -> bool {
        if !self.at_pair(b';', b';') {
            return false;
        }
        let bytes = self.src.as_bytes();
        while self.i < self.len && bytes[self.i] != b'\n' {
            self.i += 1;
        }
        true
    }

    fn skip_block_comment(&mut self) -> bool {
        if !self.at_pair(b'(', b';') {
            return false;
        }
        self.i += 2;
        let bytes = self.src.as_bytes();
        let mut depth = 1;
        while self.i + 1 < self.len && depth > 0 {
            if bytes[self.i] == b'(' && bytes[self.i + 1] == b';' {
                depth += 1;
                self.i += 2;
            } else if bytes[self.i] == b';' && bytes[self.i + 1] == b')' {
                depth -= 1;
                self.i += 2;
            } else {
                self.i += 1;
            }
        }
        true
    }

    fn parse_sexp(&mut self) -> Option<Sexp> {
        self.skip_ws_and_comments();
        if self.i >= self.len {
            return None;
        }
        match self.src.as_bytes()[self.i] {
            b'(' => self.parse_list(),
            b'"' => Some(self.parse_string()),
            _ => self.parse_atom(),
        }
    }

    fn parse_list(&mut self) -> Option<Sexp> {
        self.i += 1;
        let bytes = self.src.as_bytes();
        let mut items = Vec::new();
        loop {
            self.skip_ws_and_comments();
            if self.i >= self.len {
                return None;
            }
            if bytes.get(self.i) == Some(&b')') {
                self.i += 1;
                break;
            }
            items.push(self.parse_sexp()?);
        }
        Some(Sexp::List(items))
    }

    fn parse_string(&mut self) -> Sexp {
        let bytes = self.src.as_bytes();
        let start = self.i;
        self.i += 1;
        while self.i < self.len {
            match bytes[self.i] {
                b'\\' => self.i += 2,
                b'"' => {
                    self.i += 1;
                    break;
                }
                _ => self.i += 1,
            }
        }
        Sexp::Atom(self.src[start..self.i].to_string())
    }

    fn parse_atom(&mut self) -> Option<Sexp> {
        let bytes = self.src.as_bytes();
        let start = self.i;
        while self.i < self.len {
            let c = bytes[self.i];
            if c.is_ascii_whitespace() || c == b'(' || c == b')' {
                break;
            }
            self.i += 1;
        }
        if start == self.i {
            return None;
        }
        Some(Sexp::Atom(self.src[start..self.i].to_string()))
    }
}
