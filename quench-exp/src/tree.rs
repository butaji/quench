//! A source tree: what the readers produce before anything runs. The Lua parser produces the Lua
//! AST as a `Tree`, the QuenchCode reader produces s-expressions as a `Tree`, and `load` turns a
//! `Tree` into QuenchCode data on the heap (a node becomes an array table) for the compilers, which
//! are QuenchCode programs.
//!
//! Lua AST encoding: a node is `Node(tag, line, children)`; the tags and their children, in order:
//!
//! ```text
//! chunk      block
//! block      stat*                               (a Node with tag "block")
//! local      names exprs                         (names: a "names" node of Str)
//! attrib     Str(name) Str("const"|"close")      (a local's name in "names" when it has an attrib)
//! assign     targets exprs                       (targets/exprs: "list" nodes)
//! callstat   call                                (a "call" or "method" node)
//! if         cond block (cond block)* [block]    (pairs of test and body; an odd last is the else)
//! while      cond block
//! repeat     block cond
//! fornum     Str start limit step|Nil block
//! forin      names exprs block
//! function   target func                         (target: a "name" or "index" expr)
//! localfunc  Str func
//! return     exprs
//! break
//! goto       Str
//! label      Str
//! do         block
//! nil | true | false | vararg
//! int        Int
//! float      Float
//! str        Str
//! func       names Bool(vararg) block Str(name)
//! name       Str
//! index      obj key
//! call       f exprs
//! method     obj Str exprs
//! + - * / // % ^ .. == ~= < <= > >= & | ~ << >>   l r   (a binary operator is its node's tag)
//! and        l r
//! or         l r
//! neg | not | len | bnot   e                     (unary - not # ~)
//! table      list(items) list(field)             (field: a "field" node: key value)
//! paren      e
//! ```
//!
//! QuenchCode: an s-expression is a `List` of `Tree`s; atoms are `Sym`, `Str`, `Int`, `Float`,
//! `Bool` and `Nil`.

#[derive(Clone, Debug, PartialEq)]
pub enum Tree {
    Node(&'static str, u32, Vec<Tree>),
    List(Vec<Tree>),
    Sym(String),
    Str(Vec<u8>),
    Int(i64),
    Float(f64),
    Bool(bool),
    Nil,
}

/// What a reader builds as it recognises each construct: a `Tree` (`Trees`), or the compilers'
/// data directly on the VM heap (`Vm`), so a load never holds the program twice.
pub trait Build {
    type T;
    /// Node `tag` at `line` over `kids`.
    fn node(&mut self, tag: &'static str, line: u32, kids: Vec<Self::T>) -> Self::T;
    fn list(&mut self, items: Vec<Self::T>) -> Self::T;
    fn str(&mut self, b: &[u8]) -> Self::T;
    fn sym(&mut self, s: &str) -> Self::T;
    fn int(&mut self, i: i64) -> Self::T;
    fn float(&mut self, f: f64) -> Self::T;
    fn bool(&mut self, b: bool) -> Self::T;
    fn nil(&mut self) -> Self::T;
    /// Whether `t` is a node with one of `tags`.
    fn is_node(&self, t: &Self::T, tags: &[&str]) -> bool;
}

/// Builds `Tree`s.
pub struct Trees;

impl Build for Trees {
    type T = Tree;
    fn node(&mut self, tag: &'static str, line: u32, kids: Vec<Tree>) -> Tree {
        Tree::Node(tag, line, kids)
    }
    fn list(&mut self, items: Vec<Tree>) -> Tree {
        Tree::List(items)
    }
    fn str(&mut self, b: &[u8]) -> Tree {
        Tree::Str(b.to_vec())
    }
    fn sym(&mut self, s: &str) -> Tree {
        Tree::Sym(s.to_string())
    }
    fn int(&mut self, i: i64) -> Tree {
        Tree::Int(i)
    }
    fn float(&mut self, f: f64) -> Tree {
        Tree::Float(f)
    }
    fn bool(&mut self, b: bool) -> Tree {
        Tree::Bool(b)
    }
    fn nil(&mut self) -> Tree {
        Tree::Nil
    }
    fn is_node(&self, t: &Tree, tags: &[&str]) -> bool {
        matches!(t, Tree::Node(tag, ..) if tags.contains(tag))
    }
}

impl Tree {
    /// This tree rebuilt by `b`.
    pub fn build<B: Build>(&self, b: &mut B) -> B::T {
        let all = |b: &mut B, kids: &[Tree]| kids.iter().map(|k| k.build(b)).collect();
        match self {
            Tree::Node(tag, line, kids) => {
                let kids = all(b, kids);
                b.node(tag, *line, kids)
            }
            Tree::List(items) => {
                let items = all(b, items);
                b.list(items)
            }
            Tree::Sym(s) => b.sym(s),
            Tree::Str(s) => b.str(s),
            Tree::Int(i) => b.int(*i),
            Tree::Float(f) => b.float(*f),
            Tree::Bool(v) => b.bool(*v),
            Tree::Nil => b.nil(),
        }
    }
}
