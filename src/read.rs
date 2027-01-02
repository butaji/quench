//! QC text to a tree whose names are resolved: a variable is a slot in its function's frame.
use std::{collections::HashMap, path::{Path, PathBuf}};

#[derive(Clone, Copy)]
pub enum Op {
    Load1, Load2, Load4, Load8, Store1, Store2, Store4, Store8, Add, Sub, Mul, Div, Rem, Mulh, And, Or, Xor, Shl, Shr, Sar, Eq, Lt, Ult,
    Gt, Le, Ge, Ne, Fadd, Fsub, Fmul, Fdiv, Ctz, Single, Fsqrt, Feq, Flt, Fle, Float, Trunc, Floor, Rarely, Sys, Fresh, Catch, Throw, Call, Vals, Frame, Functions,
}

pub enum Node {
    Const(u64),
    Var(usize),
    /// Slots written in order, then the last expression.
    Let(Vec<(usize, Node)>, Box<Node>),
    Do(Vec<Node>, Box<Node>),
    If(Box<Node>, Box<Node>, Box<Node>),
    /// Back to the start of the loop with this depth.
    Again(usize),
    Loop(usize, Box<Node>),
    /// Function, arguments, and if the call is the last thing its function does.
    Call(usize, Vec<Node>, bool),
    /// The same with the function's number as the first value.
    Calls(Vec<Node>, bool),
    Machine(Op, Vec<Node>),
}

pub struct Function { pub name: String, pub params: usize, pub slots: usize, pub body: Node }
pub struct Program { pub functions: Vec<Function>, pub main: usize }

#[derive(Clone)]
enum Form { Word(String, u32), Number(u64), Text(Vec<u8>), List(Vec<Form>, u32) }

type Res<T> = Result<T, String>;

fn forms(name: &str, s: &[u8]) -> Res<Vec<Form>> {
    let (mut open, mut line, mut i): (Vec<(Vec<Form>, u32)>, u32, usize) = (vec![(Vec::new(), 0)], 1, 0);
    let bad = |line: u32, why: &str| format!("{name}:{line}: {why}");
    while i < s.len() {
        let c = s[i];
        i += 1;
        let made = match c {
            b'\n' => { line += 1; continue }
            b' ' | b'\t' | b'\r' => continue,
            b';' => { while i < s.len() && s[i] != b'\n' { i += 1 } continue }
            b'(' => { open.push((Vec::new(), line)); continue }
            b')' => { let (l, at) = open.pop().expect("a list"); if open.is_empty() { return Err(bad(line, "one ) too many")) } Form::List(l, at) }
            b'\'' => {
                let c = if s[i] == b'\\' { i += 1; escaped(s[i]) } else { s[i] };
                if s.get(i + 1) != Some(&b'\'') { return Err(bad(line, "a character ends with '")) }
                i += 2;
                Form::Number(c.into())
            }
            b'"' => {
                let mut t = Vec::new();
                while s[i] != b'"' {
                    if s[i] == b'\\' { i += 1; t.push(escaped(s[i])) } else { t.push(s[i]) }
                    if s[i] == b'\n' { line += 1 }
                    i += 1;
                }
                i += 1;
                Form::Text(t)
            }
            _ => {
                let from = i - 1;
                while i < s.len() && !b" \t\r\n();\"".contains(&s[i]) { i += 1 }
                let w = std::str::from_utf8(&s[from..i]).map_err(|_| bad(line, "not UTF-8"))?;
                number(w).map_or_else(|| Form::Word(w.into(), line), Form::Number)
            }
        };
        open.last_mut().expect("a list").0.push(made);
    }
    if open.len() > 1 { return Err(bad(open[open.len() - 1].1, "this ( is never closed")) }
    Ok(open.pop().expect("a list").0)
}

fn escaped(c: u8) -> u8 { match c { b'n' => b'\n', b't' => b'\t', b'r' => b'\r', b'0' => 0, c => c } }

fn number(w: &str) -> Option<u64> {
    let (minus, digits) = w.strip_prefix('-').map_or((false, w), |d| (true, d));
    if !digits.starts_with(|c: char| c.is_ascii_digit()) { return None }
    if digits.contains('.') { return w.parse::<f64>().ok().map(f64::to_bits) }
    let n = if let Some(h) = digits.strip_prefix("0x") { u64::from_str_radix(h, 16) } else { digits.parse() }.ok()?;
    Some(if minus { n.wrapping_neg() } else { n })
}

#[derive(Default)]
struct Names { functions: HashMap<String, (usize, usize)>, constants: HashMap<String, u64>, literals: HashMap<Vec<u8>, u64> }

struct Def { name: String, file: String, params: Vec<Form>, body: Vec<Form> }

pub fn program(file: &str) -> Res<Program> {
    // qc/ is the folder all `use` paths start from.
    let path = Path::new(file);
    let root = path.ancestors().find(|p| p.file_name().is_some_and(|n| n == "qc")).map_or_else(|| "qc".into(), Path::to_path_buf);
    let (mut names, mut defs, mut seen) = (Names::default(), Vec::new(), Vec::new());
    load(path.to_path_buf(), &root, &mut seen, &mut names, &mut defs)?;
    let main = names.functions.get("seed-main").or_else(|| names.functions.get("main")).ok_or("no main")?.0;
    let functions = defs.into_iter().map(|d| function(d, &mut names)).collect::<Res<Vec<_>>>()?;
    Ok(Program { functions, main })
}

fn load(path: PathBuf, root: &Path, seen: &mut Vec<PathBuf>, names: &mut Names, defs: &mut Vec<Def>) -> Res<()> {
    if seen.contains(&path) { return Ok(()) }
    let file = path.display().to_string();
    let text = std::fs::read(&path).map_err(|e| format!("{file}: {e}"))?;
    seen.push(path);
    for form in forms(&file, &text)? {
        let Form::List(mut l, line) = form else { return Err(format!("{file}: only (def ..), (family ..), (room ..) and (use ..) stand outside")) };
        let bad = |why: &str| format!("{file}:{line}: {why}");
        let rest = l.split_off(1.min(l.len()));
        let Some(Form::Word(head, _)) = l.first() else { return Err(bad("no def, family, room or use")) };
        let mut rest = rest.into_iter();
        let (what, body) = (rest.next().ok_or_else(|| bad("an empty form"))?, rest.collect::<Vec<_>>());
        match (head.as_str(), what) {
            ("use" | "own" | "apart", Form::Text(t)) => load(root.join(String::from_utf8_lossy(&t).as_ref()), root, seen, names, defs)?,
            ("room" | "given", Form::Word(n, _)) => {
                // What fills it behind that belongs to mix, which the seed leaves out.
                let size = constant(&body[..1.min(body.len())], names, &file)?;
                once(names, &n).map_err(|e| bad(&e))?;
                names.constants.insert(n, crate::run::room(size));
            }
            // n functions, one behind the other; number k is the function with k as its first value.
            ("family", Form::Word(n, _)) => {
                let Some(Form::Word(of, _)) = body.first() else { return Err(bad("a family is made of a function")) };
                let &(_, params) = names.functions.get(of).ok_or_else(|| bad("a family is made of a function"))?;
                let (of, count) = (of.clone(), constant(&body[1..], names, &file)?);
                once(names, &n).map_err(|e| bad(&e))?;
                names.constants.insert(n.clone(), defs.len() as u64);
                for k in 0..count {
                    let params: Vec<_> = (1..params).map(|i| Form::Word(format!("{i}th"), line)).collect();
                    let call = [Form::Word(of.clone(), line), Form::Number(k)].into_iter().chain(params.iter().cloned()).collect();
                    defs.push(Def { name: format!("{n} {k}"), file: file.clone(), params, body: vec![Form::List(call, line)] });
                }
            }
            ("only", _) => {}   // who may call what: qx asks that
            ("def", Form::Word(n, _)) => {
                let v = constant(&body, names, &file)?;
                once(names, &n).map_err(|e| bad(&e))?;
                names.constants.insert(n, v);
            }
            ("def" | "rare" | "kin" | "form" | "told" | "born" | "late" | "closed", Form::List(mut l, _)) => {
                let params = l.split_off(1.min(l.len()));
                let Some(Form::Word(n, _)) = l.pop() else { return Err(bad("a function has a name")) };
                once(names, &n).map_err(|e| bad(&e))?;
                names.functions.insert(n.clone(), (defs.len(), params.len()));
                defs.push(Def { name: n, file: file.clone(), params, body });
            }
            _ => return Err(bad("no def, family, room or use")),
        }
    }
    Ok(())
}

fn once(names: &Names, n: &str) -> Res<()> {
    if names.functions.contains_key(n) || names.constants.contains_key(n) { Err(format!("{n} is defined twice")) } else { Ok(()) }
}

/// A constant is worked out while the text is read, from the constants before it.
fn constant(body: &[Form], names: &mut Names, file: &str) -> Res<u64> {
    let mut s = Scope { names, file, vars: Vec::new(), slots: 0, loops: Vec::new() };
    Ok(crate::run::value(&s.all(body, false)?))
}

fn is_type(w: &str) -> bool { matches!(w, "int" | "num" | "val" | "place" | "result") }

fn function(d: Def, names: &mut Names) -> Res<Function> {
    let mut s = Scope { names, file: &d.file, vars: Vec::new(), slots: 0, loops: Vec::new() };
    for p in &d.params {
        let name = match p { Form::Word(n, _) => n, Form::List(l, _) => match &l[..] { [Form::Word(n, _), Form::Word(t, _)] if is_type(t) => n, _ => return Err(format!("{}: {}: a parameter is NAME or (NAME type)", d.file, d.name)) }, _ => return Err(format!("{}: {}: a parameter has a name", d.file, d.name)) };
        s.bind(name);
    }
    let params = s.slots;
    let body = match &d.body[..] { [Form::Word(t, _), rest @ ..] if is_type(t) && !rest.is_empty() => rest, all => all };
    let body = s.all(body, true).map_err(|e| format!("{e} (in {})", d.name))?;
    Ok(Function { name: d.name, params, slots: s.slots, body })
}

struct Loop { name: String, slots: Vec<usize>, depth: usize }

struct Scope<'a> { names: &'a mut Names, file: &'a str, vars: Vec<(String, usize)>, slots: usize, loops: Vec<Loop> }

impl Scope<'_> {
    fn bind(&mut self, name: &str) -> usize { self.vars.push((name.into(), self.slots)); self.slots += 1; self.slots - 1 }

    fn bad<T>(&self, line: u32, why: &str) -> Res<T> { Err(format!("{}:{line}: {why}", self.file)) }

    /// Several expressions in order. `last`: the function's last thing.
    fn all(&mut self, es: &[Form], last: bool) -> Res<Node> {
        let Some((end, before)) = es.split_last() else { return Ok(Node::Const(0)) };
        if before.is_empty() { return self.one(end, last) }
        let before = self.inside(before)?;
        Ok(Node::Do(before, Box::new(self.one(end, last)?)))
    }

    /// Values that something else still uses: no `rec` goes round from here.
    fn inside(&mut self, es: &[Form]) -> Res<Vec<Node>> {
        let loops = std::mem::take(&mut self.loops);
        let made = es.iter().map(|e| self.one(e, false)).collect();
        self.loops = loops;
        made
    }

    fn value(&mut self, e: &Form) -> Res<Box<Node>> {
        let loops = std::mem::take(&mut self.loops);
        let made = self.one(e, false);
        self.loops = loops;
        Ok(Box::new(made?))
    }

    fn one(&mut self, e: &Form, last: bool) -> Res<Node> {
        let (l, line) = match e {
            Form::Number(n) => return Ok(Node::Const(*n)),
            Form::Text(t) => return Ok(Node::Const(*self.names.literals.entry(t.clone()).or_insert_with_key(|s| crate::run::text(s)))),
            Form::Word(w, line) => {
                if let Some((_, slot)) = self.vars.iter().rev().find(|(n, _)| n == w) { return Ok(Node::Var(*slot)) }
                if let Some(c) = self.names.constants.get(w) { return Ok(Node::Const(*c)) }
                return match self.names.functions.get(w) { Some(f) => Ok(Node::Const(f.0 as u64)), None => self.bad(*line, &format!("{w} is not defined")) };
            }
            Form::List(l, line) => (l, *line),
        };
        let Some((Form::Word(head, _), rest)) = l.split_first() else { return self.bad(line, "a list starts with a name") };
        if head == "entry-of" && rest.len() == 1 { return self.one(&rest[0], last); }
        if let Some(at) = self.loops.iter().rposition(|r| r.name == *head) {
            let (slots, depth) = (self.loops[at].slots.clone(), self.loops[at].depth);
            if slots.len() != rest.len() { return self.bad(line, &format!("{head} takes {}", slots.len())) }
            // The new values are worked out before the first is written.
            let from = self.slots;
            self.slots += slots.len();
            let mut sets: Vec<_> = self.inside(rest)?.into_iter().enumerate().map(|(i, v)| (from + i, v)).collect();
            sets.extend(slots.iter().enumerate().map(|(i, s)| (*s, Node::Var(from + i))));
            return Ok(Node::Let(sets, Box::new(Node::Again(depth))));
        }
        if let Some(&(f, params)) = self.names.functions.get(head) {
            if rest.len() != params { return self.bad(line, &format!("{head} takes {params}")) }
            return Ok(Node::Call(f, self.inside(rest)?, last));
        }
        match (head.as_str(), rest) {
            ("int" | "num" | "val" | "pointer", [x]) => self.one(x, last),
            ("do", _) => self.all(rest, last),
            ("let", [Form::List(bs, _), body @ ..]) => {
                let (depth, sets) = (self.vars.len(), self.sets(bs, line)?);
                let body = self.all(body, last)?;
                self.vars.truncate(depth);
                Ok(Node::Let(sets, Box::new(body)))
            }
            ("rec", [Form::Word(name, _), Form::List(bs, _), body @ ..]) => {
                let (depth, sets) = (self.vars.len(), self.sets(bs, line)?);
                let at = self.loops.last().map_or(0, |r| r.depth + 1);
                self.loops.push(Loop { name: name.clone(), slots: sets.iter().map(|s| s.0).collect(), depth: at });
                let body = self.all(body, last)?;
                self.loops.pop();
                self.vars.truncate(depth);
                Ok(Node::Let(sets, Box::new(Node::Loop(at, Box::new(body)))))
            }
            ("if", [_, _, ..]) => self.ways(rest, None, last),
            ("case", [x, more @ ..]) => {
                let x = *self.value(x)?;
                let slot = self.slots;
                self.slots += 1;
                Ok(Node::Let(vec![(slot, x)], Box::new(self.ways(more, Some(slot), last)?)))
            }
            ("and" | "or", [_, ..]) => self.joined(head == "and", rest, last),
            ("not", [x]) => Ok(Node::If(self.value(x)?, Box::new(Node::Const(0)), Box::new(Node::Const(1)))),
            _ => {
                let Some((op, n)) = op(head) else { return self.bad(line, &format!("{head} is not defined")) };
                // + - * & | take any number of values, from the left.
                let args = self.inside(rest)?;
                if args.len() >= n && matches!(op, Op::Call) { return Ok(Node::Calls(args, last)) }
                if args.len() == n || args.len() > n && matches!(op, Op::Sys) { return Ok(Node::Machine(op, args)) }
                if args.len() < n || !matches!(op, Op::Add | Op::Sub | Op::Mul | Op::And | Op::Or | Op::Xor) { return self.bad(line, &format!("{head} takes {n}")) }
                Ok(args.into_iter().reduce(|a, b| Node::Machine(op, vec![a, b])).expect("two"))
            }
        }
    }

    fn joined(&mut self, is_and: bool, es: &[Form], last: bool) -> Res<Node> {
        let [x, more @ ..] = es else { unreachable!() };
        if more.is_empty() { return self.one(x, last) }
        let (c, more) = (self.value(x)?, Box::new(self.joined(is_and, more, last)?));
        Ok(if is_and { Node::If(c, more, Box::new(Node::Const(0))) } else { Node::If(c, Box::new(Node::Const(1)), more) })
    }

    /// C A C A .. E: the first way whose test is true; with a slot, whose value is the slot's.
    fn ways(&mut self, ways: &[Form], slot: Option<usize>, last: bool) -> Res<Node> {
        match ways {
            [] => Ok(Node::Const(0)),
            [e] => self.one(e, last),
            [c, a, more @ ..] => {
                // (a b) as a key stands for either
                let c = match (slot, c) {
                    (Some(s), Form::List(keys, _)) => {
                        let mut any = Node::Const(0);
                        for k in keys { any = Node::Machine(Op::Or, vec![any, Node::Machine(Op::Eq, vec![Node::Var(s), *self.value(k)?])]) }
                        Box::new(any)
                    }
                    (Some(s), c) => Box::new(Node::Machine(Op::Eq, vec![Node::Var(s), *self.value(c)?])),
                    _ => self.value(c)?,
                };
                Ok(Node::If(c, Box::new(self.one(a, last)?), Box::new(self.ways(more, slot, last)?)))
            }
        }
    }

    fn sets(&mut self, bs: &[Form], line: u32) -> Res<Vec<(usize, Node)>> {
        let mut sets = Vec::new();
        for pair in bs.chunks(2) {
            let [Form::Word(name, _), e] = pair else { return self.bad(line, "names and values stand in turn") };
            let e = *self.value(e)?;
            sets.push((self.bind(name), e));
        }
        Ok(sets)
    }
}

/// An operation and how many values it takes.
fn op(name: &str) -> Option<(Op, usize)> {
    Some(match name {
        "load1" => (Op::Load1, 2), "load2" => (Op::Load2, 2), "load4" => (Op::Load4, 2), "load8" | "loadv" => (Op::Load8, 2),
        "store1" => (Op::Store1, 3), "store2" => (Op::Store2, 3), "store4" => (Op::Store4, 3), "store8" => (Op::Store8, 3),
        "+" => (Op::Add, 2), "-" => (Op::Sub, 2), "*" => (Op::Mul, 2), "/" => (Op::Div, 2), "%" => (Op::Rem, 2), "mulh" => (Op::Mulh, 2),
        "&" => (Op::And, 2), "|" => (Op::Or, 2), "^" => (Op::Xor, 2), "<<" => (Op::Shl, 2), ">>" => (Op::Shr, 2), ">>>" => (Op::Sar, 2),
        "=" => (Op::Eq, 2), "!=" => (Op::Ne, 2), "<" => (Op::Lt, 2), ">" => (Op::Gt, 2), "<=" => (Op::Le, 2), ">=" => (Op::Ge, 2), "u<" => (Op::Ult, 2),
        "f+" => (Op::Fadd, 2), "f-" => (Op::Fsub, 2), "f*" => (Op::Fmul, 2), "f/" => (Op::Fdiv, 2), "ctz" => (Op::Ctz, 1), "f32" => (Op::Single, 2), "fsqrt" => (Op::Fsqrt, 1),
        "f=" => (Op::Feq, 2), "f<" => (Op::Flt, 2), "f<=" => (Op::Fle, 2), "float" => (Op::Float, 1), "trunc" => (Op::Trunc, 1), "floor" => (Op::Floor, 1), "rarely" => (Op::Rarely, 1),
        "sys" => (Op::Sys, 1), "fresh" => (Op::Fresh, 1), "catch" => (Op::Catch, 2), "throw" => (Op::Throw, 1), "call" => (Op::Call, 1),
        "vals" => (Op::Vals, 0), "frame" => (Op::Frame, 1), "functions" => (Op::Functions, 0),
        _ => return None,
    })
}
