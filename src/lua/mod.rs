//! Lua 5.4 source to its syntax tree: parsed by the QuenchCode parser (qc/parse.qc, qc/lua-grammar.qc),
//! natively compiled. A tree is a table: a node is `{tag, line, kid...}`; the tags and their children,
//! in order (a list's or names' items follow its line; a string is a string value):
//!
//! ```text
//! chunk      block
//! block      stat*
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
//! func       names Bool(vararg) block Str(name)   (name: as written, empty when anonymous)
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

pub mod load;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod awfy_tests;
