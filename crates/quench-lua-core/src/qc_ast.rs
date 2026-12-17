//! The Lua AST as a plain term, the input of `lua-lower` (`dsl/lua-lower.qc`). One generic
//! conversion: every node becomes `(tag fields...)` with the field layout that file documents.
//! No lowering decisions are made here; spans are dropped (the QuenchCode lowering reports no
//! errors: anything it cannot lower falls back to the Rust lowering).

use quench_core::term::{Store, T};
use quench_lua_syntax::parse_chunk;
use quench_lua_syntax::ast::{BinOp, Block, CallExpr, Expr, FuncBody, LValue, LocalAttr, Stmt, TableField, UnOp};

/// A block: the list of its statements.
pub fn block(s: &mut Store, b: &Block) -> T {
    let items: Vec<T> = b.stmts.iter().map(|st| stmt(s, st)).collect();
    s.list(&items)
}

/// An option: `()` for none, `(x)` for some.
fn option(s: &mut Store, x: Option<T>) -> T {
    match x {
        Some(t) => s.list(&[t]),
        None => s.nil,
    }
}

fn name(s: &mut Store, n: &str) -> T {
    s.bytes(n.as_bytes())
}

fn names(s: &mut Store, ns: &[String]) -> T {
    let items: Vec<T> = ns.iter().map(|n| name(s, n)).collect();
    s.list(&items)
}

fn exprs(s: &mut Store, es: &[Expr]) -> T {
    let items: Vec<T> = es.iter().map(|e| expr(s, e)).collect();
    s.list(&items)
}

fn stmt(s: &mut Store, st: &Stmt) -> T {
    match st {
        Stmt::Do { body } => {
            let b = block(s, body);
            s.app("do", &[b])
        }
        Stmt::Assign { targets, values, .. } => {
            let ts: Vec<T> = targets.iter().map(|t| lvalue(s, t)).collect();
            let ts = s.list(&ts);
            let vs = exprs(s, values);
            s.app("assign", &[ts, vs])
        }
        Stmt::Local { names: ns, values, .. } => local_stmt(s, ns, values),
        Stmt::LocalFunc { name: n, func } => {
            let n = name(s, n);
            let f = funcbody(s, func);
            s.app("localfunc", &[n, f])
        }
        Stmt::FuncDecl { path, method, func } => {
            let p = names(s, path);
            let m = method.as_deref().map_or(s.nil, |m| name(s, m));
            let f = funcbody(s, func);
            s.app("funcdecl", &[p, m, f])
        }
        Stmt::Call(c) => {
            let c = callexpr(s, c);
            s.app("call", &[c])
        }
        _ => control_stmt(s, st),
    }
}

/// The control-flow statements: conditionals and loops.
fn control_stmt(s: &mut Store, st: &Stmt) -> T {
    match st {
        Stmt::If { branches, else_block } => {
            let bs: Vec<T> = branches
                .iter()
                .map(|(cond, body)| {
                    let c = expr(s, cond);
                    let b = block(s, body);
                    s.list(&[c, b])
                })
                .collect();
            let bs = s.list(&bs);
            let eb = else_block.as_ref().map(|b| block(s, b));
            let eb = option(s, eb);
            s.app("if", &[bs, eb])
        }
        Stmt::While { .. } | Stmt::Repeat { .. } | Stmt::ForNum { .. } | Stmt::ForIn { .. } => loop_stmt(s, st),
        Stmt::Return { values, .. } => {
            let vs = exprs(s, values);
            s.app("return", &[vs])
        }
        _ => match st {
            Stmt::Break(_) => s.app("break", &[]),
            Stmt::Label { .. } => s.app("label", &[]),
            _ => s.app("goto", &[]),
        },
    }
}

/// `local` with its attributed names.
fn local_stmt(s: &mut Store, ns: &[(String, LocalAttr)], values: &[Expr]) -> T {
    let pairs: Vec<T> = ns
        .iter()
        .map(|(n, attr)| {
            let n = name(s, n);
            let a = s.atom(attr_name(*attr));
            s.list(&[n, a])
        })
        .collect();
    let pairs = s.list(&pairs);
    let vs = exprs(s, values);
    s.app("local", &[pairs, vs])
}

fn attr_name(a: LocalAttr) -> &'static str {
    match a {
        LocalAttr::None => "none",
        LocalAttr::Const => "const",
        LocalAttr::Close => "close",
    }
}

fn funcbody(s: &mut Store, f: &FuncBody) -> T {
    let ps = names(s, &f.params);
    let v = s.atom(if f.variadic { "true" } else { "false" });
    let b = block(s, &f.body);
    s.app("funcbody", &[ps, v, b])
}

/// `(callexpr CALLEE METHOD ARGS LOAD)`. LOAD is the parsed source of a literal `load "..."` call
/// (an option: `(block)`, or `()` when the source does not parse); the lowering decides its meaning.
fn callexpr(s: &mut Store, c: &CallExpr) -> T {
    let callee = expr(s, &c.callee);
    let m = c.method.as_deref().map_or(s.nil, |m| name(s, m));
    let args = exprs(s, &c.args);
    let loaded = literal_load_source(c).and_then(|src| parse_chunk(src).ok());
    let loaded = loaded.map(|chunk| block(s, &chunk));
    let loaded = option(s, loaded);
    s.app("callexpr", &[callee, m, args, loaded])
}

/// The source of a `load "<literal>"` call: a callee named `load`, one string argument, no method.
fn literal_load_source(c: &CallExpr) -> Option<&[u8]> {
    match (c.callee.as_ref(), c.args.as_slice()) {
        (Expr::Name(n, _), [Expr::Str(src, _)]) if n == "load" && c.method.is_none() => Some(src),
        _ => None,
    }
}

fn lvalue(s: &mut Store, t: &LValue) -> T {
    match t {
        LValue::Name { name: n, .. } => {
            let n = name(s, n);
            s.app("lname", &[n])
        }
        LValue::Field { table, key, .. } => {
            let e = expr(s, table);
            let k = name(s, key);
            s.app("lfield", &[e, k])
        }
        LValue::Index { table, key, .. } => {
            let e = expr(s, table);
            let k = expr(s, key);
            s.app("lindex", &[e, k])
        }
    }
}

fn expr(s: &mut Store, e: &Expr) -> T {
    match e {
        Expr::Nil(_) => s.app("nil", &[]),
        Expr::Bool(b, _) => {
            let v = s.atom(if *b { "true" } else { "false" });
            s.app("bool", &[v])
        }
        Expr::Int(i, _) => {
            let v = s.int(*i);
            s.app("int", &[v])
        }
        Expr::Float(f, _) => {
            let v = s.f64(*f);
            s.app("float", &[v])
        }
        Expr::Str(b, _) => {
            let v = s.bytes(b);
            s.app("str", &[v])
        }
        Expr::Vararg(_) => s.app("vararg", &[]),
        Expr::Name(n, _) => {
            let n = name(s, n);
            s.app("name", &[n])
        }
        Expr::Paren(inner, _) => {
            let i = expr(s, inner);
            s.app("paren", &[i])
        }
        _ => operator_expr(s, e),
    }
}

/// The loop statements.
fn loop_stmt(s: &mut Store, st: &Stmt) -> T {
    match st {
        Stmt::While { cond, body } => {
            let c = expr(s, cond);
            let b = block(s, body);
            s.app("while", &[c, b])
        }
        Stmt::Repeat { body, cond } => {
            let b = block(s, body);
            let c = expr(s, cond);
            s.app("repeat", &[b, c])
        }
        Stmt::ForNum { var, start, stop, step, body, .. } => {
            let v = name(s, var);
            let a = expr(s, start);
            let z = expr(s, stop);
            let st = step.as_ref().map(|e| expr(s, e));
            let st = option(s, st);
            let b = block(s, body);
            s.app("fornum", &[v, a, z, st, b])
        }
        Stmt::ForIn { vars, iters, body, .. } => {
            let vs = names(s, vars);
            let is = exprs(s, iters);
            let b = block(s, body);
            s.app("forin", &[vs, is, b])
        }
        _ => unreachable!("control_stmt routes the loop forms here"),
    }
}

/// Operators, table constructors, function values and indexing.
fn operator_expr(s: &mut Store, e: &Expr) -> T {
    match e {
        Expr::Unary { op, expr: inner, .. } => {
            let o = s.atom(unop_name(*op));
            let i = expr(s, inner);
            s.app("unop", &[o, i])
        }
        Expr::Binary { op, left, right, .. } => {
            let o = s.atom(binop_name(*op));
            let l = expr(s, left);
            let r = expr(s, right);
            s.app("binop", &[o, l, r])
        }
        Expr::Table { fields, .. } => {
            let items: Vec<T> = fields.iter().map(|f| field(s, f)).collect();
            let items = s.list(&items);
            s.app("table", &[items])
        }
        Expr::Function(f) => {
            let f = funcbody(s, f);
            s.app("function", &[f])
        }
        Expr::Call(c) => {
            let c = callexpr(s, c);
            s.app("call", &[c])
        }
        Expr::Field { table, key, .. } => {
            let t = expr(s, table);
            let k = name(s, key);
            s.app("field", &[t, k])
        }
        Expr::Index { table, key, .. } => {
            let t = expr(s, table);
            let k = expr(s, key);
            s.app("index", &[t, k])
        }
        _ => unreachable!("expr handles the literal, name and call forms"),
    }
}

fn field(s: &mut Store, f: &TableField) -> T {
    match f {
        TableField::Positional(e) => {
            let e = expr(s, e);
            s.app("positional", &[e])
        }
        TableField::Named(n, e) => {
            let n = name(s, n);
            let e = expr(s, e);
            s.app("named", &[n, e])
        }
        TableField::Indexed(k, e) => {
            let k = expr(s, k);
            let e = expr(s, e);
            s.app("indexed", &[k, e])
        }
    }
}

fn unop_name(op: UnOp) -> &'static str {
    match op {
        UnOp::Neg => "neg",
        UnOp::Not => "not",
        UnOp::Len => "len",
        UnOp::BitNot => "bnot",
    }
}

fn binop_name(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "add",
        BinOp::Sub => "sub",
        BinOp::Mul => "mul",
        BinOp::Div => "div",
        BinOp::IDiv => "idiv",
        BinOp::Mod => "mod",
        BinOp::Pow => "pow",
        BinOp::Concat => "concat",
        BinOp::Band => "band",
        BinOp::Bor => "bor",
        BinOp::Bxor => "bxor",
        BinOp::Shl => "shl",
        BinOp::Shr => "shr",
        BinOp::Eq => "eq",
        BinOp::Ne => "ne",
        BinOp::Lt => "lt",
        BinOp::Le => "le",
        BinOp::Gt => "gt",
        BinOp::Ge => "ge",
        BinOp::And => "and",
        BinOp::Or => "or",
    }
}
