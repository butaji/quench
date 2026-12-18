//! Zero-VM buffered evaluator for straight-line scripts (e.g. `print("hi")`).

use std::io::Write;

use quench_lua::ast::{BinOp, Block, CallExpr, Expr, LValue, LocalAttr, Stmt, UnOp};

const PRINT_ARG_SEP: u8 = b'\t';
const PRINT_LINE_END: u8 = b'\n';
const RADIX_MIN: i64 = 2;
const RADIX_MAX: i64 = 36;
const BINARY_ARGS_MAX: usize = 2;
const LARGE_INT_FLOAT: f64 = 1e14;
const SMALL_FLOAT_ABS: f64 = 1e-4;

#[derive(Clone, Debug, PartialEq)]
enum MiniVal {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Vec<u8>),
}

struct Env {
    vars: Vec<(String, MiniVal)>,
    frames: Vec<usize>,
    out: Vec<u8>,
}

/// Evaluates straight-line scripts with no loops, closures, tables, or mutations outside locals.
/// Returns `None` cleanly without producing any output if any construct cannot be evaluated identically to Lua 5.4.
pub fn try_eval(block: &Block) -> Option<()> {
    let out = eval_to_vec(block)?;
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(&out).ok()?;
    stdout.flush().ok()?;
    Some(())
}

pub(crate) fn eval_to_vec(block: &Block) -> Option<Vec<u8>> {
    let mut scopes = vec![Vec::new()];
    if !block_admissible(block, &mut scopes) {
        return None;
    }
    let mut env = Env { vars: Vec::new(), frames: vec![0], out: Vec::new() };
    eval_block(block, &mut env)?;
    Some(env.out)
}

fn is_local_in(scopes: &[Vec<String>], name: &str) -> bool {
    scopes.iter().rev().any(|s| s.iter().any(|n| n == name))
}

fn block_admissible(block: &Block, scopes: &mut Vec<Vec<String>>) -> bool {
    scopes.push(Vec::new());
    let ok = block.stmts.iter().all(|s| stmt_admissible(s, scopes));
    scopes.pop();
    ok
}

fn stmt_admissible(stmt: &Stmt, scopes: &mut Vec<Vec<String>>) -> bool {
    match stmt {
        Stmt::Do { body } => block_admissible(body, scopes),
        Stmt::Local { names, values, .. } => local_admissible(names, values, scopes),
        Stmt::Assign { targets, values, .. } => {
            targets.iter().all(|lv| matches!(lv, LValue::Name { name, .. } if is_local_in(scopes, name)))
                && values.iter().all(|e| expr_admissible(e, scopes))
        }
        Stmt::If { branches, else_block } => {
            branches.iter().all(|(c, b)| expr_admissible(c, scopes) && block_admissible(b, scopes))
                && else_block.as_ref().is_none_or(|b| block_admissible(b, scopes))
        }
        Stmt::Call(call) => stmt_call_admissible(call, scopes),
        _ => false,
    }
}

fn local_admissible(names: &[(String, LocalAttr)], values: &[Expr], scopes: &mut Vec<Vec<String>>) -> bool {
    if names.iter().any(|(_, attr)| *attr == LocalAttr::Close) {
        return false;
    }
    if !values.iter().all(|e| expr_admissible(e, scopes)) {
        return false;
    }
    if let Some(top) = scopes.last_mut() {
        for (name, _) in names {
            top.push(name.clone());
        }
    }
    true
}

fn stmt_call_admissible(call: &CallExpr, scopes: &[Vec<String>]) -> bool {
    call.method.is_none()
        && matches!(&*call.callee, Expr::Name(n, _) if n == "print" && !is_local_in(scopes, n))
        && call.args.iter().all(|a| expr_admissible(a, scopes))
}

fn expr_admissible(expr: &Expr, scopes: &[Vec<String>]) -> bool {
    match expr {
        Expr::Nil(_) | Expr::Bool(..) | Expr::Int(..) | Expr::Float(..) | Expr::Str(..) => true,
        Expr::Name(n, _) => is_local_in(scopes, n),
        Expr::Paren(inner, _) | Expr::Unary { expr: inner, .. } => expr_admissible(inner, scopes),
        Expr::Binary { op, left, right, .. } => {
            !matches!(op, BinOp::Pow | BinOp::Band | BinOp::Bor | BinOp::Bxor | BinOp::Shl | BinOp::Shr)
                && expr_admissible(left, scopes)
                && expr_admissible(right, scopes)
        }
        Expr::Call(call) => expr_call_admissible(call, scopes),
        _ => false,
    }
}

fn expr_call_admissible(call: &CallExpr, scopes: &[Vec<String>]) -> bool {
    if call.method.is_some() {
        return false;
    }
    let Expr::Name(n, _) = &*call.callee else {
        return false;
    };
    if is_local_in(scopes, n) {
        return false;
    }
    let arity_ok = match n.as_str() {
        "tostring" | "type" => call.args.len() == 1,
        "tonumber" => (1..=BINARY_ARGS_MAX).contains(&call.args.len()),
        _ => false,
    };
    arity_ok && call.args.iter().all(|a| expr_admissible(a, scopes))
}

impl Env {
    fn push_scope(&mut self) {
        self.frames.push(self.vars.len());
    }

    fn pop_scope(&mut self) {
        if let Some(mark) = self.frames.pop() {
            self.vars.truncate(mark);
        }
    }

    fn get(&self, name: &str) -> Option<&MiniVal> {
        self.vars.iter().rev().find_map(|(n, v)| (n == name).then_some(v))
    }

    fn set(&mut self, name: &str, val: MiniVal) -> Option<()> {
        let slot = self.vars.iter_mut().rev().find_map(|(n, v)| (n == name).then_some(v))?;
        *slot = val;
        Some(())
    }
}

fn eval_block(block: &Block, env: &mut Env) -> Option<()> {
    env.push_scope();
    for stmt in &block.stmts {
        if eval_stmt(stmt, env).is_none() {
            env.pop_scope();
            return None;
        }
    }
    env.pop_scope();
    Some(())
}

fn eval_stmt(stmt: &Stmt, env: &mut Env) -> Option<()> {
    match stmt {
        Stmt::Do { body } => eval_block(body, env),
        Stmt::Local { names, values, .. } => eval_local(names, values, env),
        Stmt::Assign { targets, values, .. } => eval_assign(targets, values, env),
        Stmt::If { branches, else_block } => eval_if(branches, else_block.as_ref(), env),
        Stmt::Call(call) => eval_print(&call.args, env),
        _ => None,
    }
}

fn eval_local(names: &[(String, LocalAttr)], values: &[Expr], env: &mut Env) -> Option<()> {
    let mut vals = Vec::with_capacity(values.len());
    for e in values {
        vals.push(eval_expr(e, env)?);
    }
    for (idx, (name, _)) in names.iter().enumerate() {
        let v = vals.get(idx).cloned().unwrap_or(MiniVal::Nil);
        env.vars.push((name.clone(), v));
    }
    Some(())
}

fn eval_assign(targets: &[LValue], values: &[Expr], env: &mut Env) -> Option<()> {
    let mut vals = Vec::with_capacity(values.len());
    for e in values {
        vals.push(eval_expr(e, env)?);
    }
    for (idx, lv) in targets.iter().enumerate() {
        let LValue::Name { name, .. } = lv else {
            return None;
        };
        let v = vals.get(idx).cloned().unwrap_or(MiniVal::Nil);
        env.set(name, v)?;
    }
    Some(())
}

fn eval_if(branches: &[(Expr, Block)], else_block: Option<&Block>, env: &mut Env) -> Option<()> {
    for (cond, body) in branches {
        if is_truthy(&eval_expr(cond, env)?) {
            return eval_block(body, env);
        }
    }
    if let Some(eb) = else_block {
        eval_block(eb, env)
    } else {
        Some(())
    }
}

fn eval_print(args: &[Expr], env: &mut Env) -> Option<()> {
    let mut vals = Vec::with_capacity(args.len());
    for a in args {
        vals.push(eval_expr(a, env)?);
    }
    for (idx, v) in vals.iter().enumerate() {
        if idx > 0 {
            env.out.push(PRINT_ARG_SEP);
        }
        format_val(v, &mut env.out)?;
    }
    env.out.push(PRINT_LINE_END);
    Some(())
}

fn is_truthy(v: &MiniVal) -> bool {
    !matches!(v, MiniVal::Nil | MiniVal::Bool(false))
}

fn eval_expr(expr: &Expr, env: &mut Env) -> Option<MiniVal> {
    match expr {
        Expr::Nil(_) => Some(MiniVal::Nil),
        Expr::Bool(b, _) => Some(MiniVal::Bool(*b)),
        Expr::Int(i, _) => Some(MiniVal::Int(*i)),
        Expr::Float(f, _) => Some(MiniVal::Float(*f)),
        Expr::Str(s, _) => Some(MiniVal::Str(s.clone())),
        Expr::Name(n, _) => env.get(n).cloned(),
        Expr::Paren(inner, _) => eval_expr(inner, env),
        Expr::Unary { op, expr: inner, .. } => eval_unary(*op, eval_expr(inner, env)?),
        Expr::Binary { op, left, right, .. } => eval_binary(*op, left, right, env),
        Expr::Call(call) => eval_pure_call(call, env),
        _ => None,
    }
}

fn eval_unary(op: UnOp, v: MiniVal) -> Option<MiniVal> {
    match op {
        UnOp::Not => Some(MiniVal::Bool(!is_truthy(&v))),
        UnOp::Len => match v {
            MiniVal::Str(s) => Some(MiniVal::Int(s.len() as i64)),
            _ => None,
        },
        UnOp::Neg => match v {
            MiniVal::Int(i) => Some(MiniVal::Int(i.wrapping_neg())),
            MiniVal::Float(f) => Some(MiniVal::Float(-f)),
            _ => None,
        },
        UnOp::BitNot => match v {
            MiniVal::Int(i) => Some(MiniVal::Int(!i)),
            _ => None,
        },
    }
}

fn eval_binary(op: BinOp, left: &Expr, right: &Expr, env: &mut Env) -> Option<MiniVal> {
    let lv = eval_expr(left, env)?;
    match op {
        BinOp::And => return if is_truthy(&lv) { eval_expr(right, env) } else { Some(lv) },
        BinOp::Or => return if is_truthy(&lv) { Some(lv) } else { eval_expr(right, env) },
        _ => {}
    }
    let rv = eval_expr(right, env)?;
    if op == BinOp::Concat {
        return eval_concat(&lv, &rv);
    }
    if matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) {
        return eval_cmp(op, &lv, &rv);
    }
    eval_arith(op, &lv, &rv)
}

fn eval_concat(a: &MiniVal, b: &MiniVal) -> Option<MiniVal> {
    let mut out = Vec::new();
    match a {
        MiniVal::Str(s) => out.extend_from_slice(s),
        MiniVal::Int(_) | MiniVal::Float(_) => format_val(a, &mut out)?,
        _ => return None,
    }
    match b {
        MiniVal::Str(s) => out.extend_from_slice(s),
        MiniVal::Int(_) | MiniVal::Float(_) => format_val(b, &mut out)?,
        _ => return None,
    }
    Some(MiniVal::Str(out))
}

fn eval_arith(op: BinOp, a: &MiniVal, b: &MiniVal) -> Option<MiniVal> {
    match (a, b) {
        (MiniVal::Int(x), MiniVal::Int(y)) => eval_int_arith(op, *x, *y),
        (MiniVal::Int(_) | MiniVal::Float(_), MiniVal::Int(_) | MiniVal::Float(_)) => {
            eval_float_arith(op, as_f64(a)?, as_f64(b)?)
        }
        _ => None,
    }
}

fn eval_int_arith(op: BinOp, x: i64, y: i64) -> Option<MiniVal> {
    match op {
        BinOp::Add => Some(MiniVal::Int(x.wrapping_add(y))),
        BinOp::Sub => Some(MiniVal::Int(x.wrapping_sub(y))),
        BinOp::Mul => Some(MiniVal::Int(x.wrapping_mul(y))),
        BinOp::Div => Some(MiniVal::Float(x as f64 / y as f64)),
        BinOp::IDiv if y != 0 => Some(MiniVal::Int(lua_idiv(x, y))),
        BinOp::Mod if y != 0 => Some(MiniVal::Int(lua_mod(x, y))),
        _ => None,
    }
}

fn eval_float_arith(op: BinOp, x: f64, y: f64) -> Option<MiniVal> {
    let f = match op {
        BinOp::Add => x + y,
        BinOp::Sub => x - y,
        BinOp::Mul => x * y,
        BinOp::Div => x / y,
        BinOp::IDiv => (x / y).floor(),
        BinOp::Mod => x - (x / y).floor() * y,
        _ => return None,
    };
    Some(MiniVal::Float(f))
}

fn lua_idiv(x: i64, y: i64) -> i64 {
    let mut q = x.wrapping_div(y);
    let r = x.wrapping_rem(y);
    if r != 0 && (r ^ y) < 0 {
        q = q.wrapping_sub(1);
    }
    q
}

fn lua_mod(x: i64, y: i64) -> i64 {
    let mut r = x.wrapping_rem(y);
    if r != 0 && (r ^ y) < 0 {
        r = r.wrapping_add(y);
    }
    r
}

fn as_f64(v: &MiniVal) -> Option<f64> {
    match v {
        MiniVal::Int(i) => Some(*i as f64),
        MiniVal::Float(f) => Some(*f),
        _ => None,
    }
}

fn eval_cmp(op: BinOp, a: &MiniVal, b: &MiniVal) -> Option<MiniVal> {
    if matches!(op, BinOp::Eq | BinOp::Ne) {
        let eq = vals_equal(a, b);
        return Some(MiniVal::Bool(if op == BinOp::Eq { eq } else { !eq }));
    }
    let ord = match (a, b) {
        (MiniVal::Int(x), MiniVal::Int(y)) => Some(x.cmp(y)),
        (MiniVal::Str(x), MiniVal::Str(y)) => Some(x.cmp(y)),
        (MiniVal::Int(_) | MiniVal::Float(_), MiniVal::Int(_) | MiniVal::Float(_)) => None,
        _ => return None,
    };
    if let Some(o) = ord {
        return Some(MiniVal::Bool(ord_matches(op, o)));
    }
    let (fx, fy) = (as_f64(a)?, as_f64(b)?);
    if fx.is_nan() || fy.is_nan() {
        return Some(MiniVal::Bool(false));
    }
    let res = match op {
        BinOp::Lt => fx < fy,
        BinOp::Le => fx <= fy,
        BinOp::Gt => fx > fy,
        _ => fx >= fy,
    };
    Some(MiniVal::Bool(res))
}

fn ord_matches(op: BinOp, o: std::cmp::Ordering) -> bool {
    match op {
        BinOp::Lt => o.is_lt(),
        BinOp::Le => o.is_le(),
        BinOp::Gt => o.is_gt(),
        _ => o.is_ge(),
    }
}

fn vals_equal(a: &MiniVal, b: &MiniVal) -> bool {
    match (a, b) {
        (MiniVal::Nil, MiniVal::Nil) => true,
        (MiniVal::Bool(x), MiniVal::Bool(y)) => x == y,
        (MiniVal::Int(x), MiniVal::Int(y)) => x == y,
        (MiniVal::Float(x), MiniVal::Float(y)) => x == y,
        (MiniVal::Int(x), MiniVal::Float(y)) | (MiniVal::Float(y), MiniVal::Int(x)) => {
            (*x as f64) == *y && (*y as i64) == *x
        }
        (MiniVal::Str(x), MiniVal::Str(y)) => x == y,
        _ => false,
    }
}

fn eval_pure_call(call: &CallExpr, env: &mut Env) -> Option<MiniVal> {
    let Expr::Name(name, _) = &*call.callee else {
        return None;
    };
    let arg0 = eval_expr(&call.args[0], env)?;
    match name.as_str() {
        "type" => Some(MiniVal::Str(type_name(&arg0).to_vec())),
        "tostring" => {
            let mut buf = Vec::new();
            format_val(&arg0, &mut buf)?;
            Some(MiniVal::Str(buf))
        }
        "tonumber" => eval_tonumber(arg0, call.args.get(1), env),
        _ => None,
    }
}

fn eval_tonumber(arg0: MiniVal, base_expr: Option<&Expr>, env: &mut Env) -> Option<MiniVal> {
    if let Some(be) = base_expr {
        let MiniVal::Int(base) = eval_expr(be, env)? else {
            return None;
        };
        if !(RADIX_MIN..=RADIX_MAX).contains(&base) {
            return None;
        }
        let MiniVal::Str(bytes) = arg0 else {
            return None;
        };
        let s = std::str::from_utf8(&bytes).ok()?.trim();
        return Some(i64::from_str_radix(s, base as u32).map_or(MiniVal::Nil, MiniVal::Int));
    }
    match arg0 {
        MiniVal::Int(_) | MiniVal::Float(_) => Some(arg0),
        MiniVal::Str(bytes) => parse_decimal_num(&bytes),
        _ => Some(MiniVal::Nil),
    }
}

fn parse_decimal_num(bytes: &[u8]) -> Option<MiniVal> {
    let s = std::str::from_utf8(bytes).ok()?.trim();
    if let Ok(i) = s.parse::<i64>() {
        return Some(MiniVal::Int(i));
    }
    if s.contains('.') && let Ok(f) = s.parse::<f64>() {
        return Some(MiniVal::Float(f));
    }
    None
}

fn type_name(v: &MiniVal) -> &'static [u8] {
    match v {
        MiniVal::Nil => b"nil",
        MiniVal::Bool(_) => b"boolean",
        MiniVal::Int(_) | MiniVal::Float(_) => b"number",
        MiniVal::Str(_) => b"string",
    }
}

fn format_val(v: &MiniVal, out: &mut Vec<u8>) -> Option<()> {
    match v {
        MiniVal::Nil => out.extend_from_slice(b"nil"),
        MiniVal::Bool(true) => out.extend_from_slice(b"true"),
        MiniVal::Bool(false) => out.extend_from_slice(b"false"),
        MiniVal::Int(i) => {
            let _ = write!(out, "{i}");
        }
        MiniVal::Float(f) => format_simple_float(*f, out)?,
        MiniVal::Str(s) => out.extend_from_slice(s),
    }
    Some(())
}

fn format_simple_float(f: f64, out: &mut Vec<u8>) -> Option<()> {
    if !f.is_finite() {
        return None;
    }
    if f == 0.0 {
        out.extend_from_slice(if f.is_sign_negative() { b"-0.0" } else { b"0.0" });
        return Some(());
    }
    if f.abs() >= LARGE_INT_FLOAT || f.abs() < SMALL_FLOAT_ABS {
        return None;
    }
    if f.fract() == 0.0 {
        let _ = write!(out, "{}.0", f as i64);
        return Some(());
    }
    None
}
