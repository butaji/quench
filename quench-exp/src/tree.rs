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
//! binop      Str(op) l r                         (op: + - * / // % ^ .. == ~= < <= > >= & | ~ << >>)
//! unop       Str(op) e                           (op: - not # ~)
//! and        l r
//! or         l r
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
