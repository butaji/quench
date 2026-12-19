//! JavaScript front end: parses and checks early errors using `oxc_parser` + `oxc_semantic`, then
//! lowers the AST directly into QuenchCode `Blocks` consumed by `qc/js-interp.qc`.

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, ArrayExpressionElement, ArrowFunctionBody, AssignmentOperator, AssignmentTarget,
    AssignmentTargetMaybeDefault, AssignmentTargetProperty, BinaryOperator, BindingPattern,
    CatchParameter, ChainElement, ClassElement, Declaration, ExportDefaultDeclarationKind,
    Expression, ForStatementInit, ForStatementLeft, Function, FunctionBody, LogicalOperator,
    MethodDefinitionKind, ObjectPropertyKind, PropertyKey, PropertyKind, SimpleAssignmentTarget,
    Statement, UnaryOperator, UpdateOperator, VariableDeclaration, VariableDeclarationKind,
};
use oxc_parser::{ParseOptions, Parser};
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;

use crate::block::{Blocks, Ref};
use crate::qc::boot;
use crate::value::Value;
use crate::vm::Vm;

pub mod rt;
pub use rt::open;

/// The engine's QuenchCode runtime in load order, each file with the chunk name it loads under.
pub const RUNTIME: [(&str, &str); 8] = [
    ("qc/es-rt.qc", "es-rt"),
    ("qc/es-date.qc", "es-date"),
    ("qc/es-promise.qc", "es-promise"),
    ("qc/es-collections.qc", "es-collections"),
    ("qc/es-typedarray.qc", "es-typedarray"),
    ("qc/es-re.qc", "es-re"),
    ("qc/es-temporal.qc", "es-temporal"),
    ("qc/es-intl.qc", "es-intl"),
];

pub fn sources() -> Result<Vec<(String, &'static str)>, String> {
    use crate::qc::mix::project::JS_INTERP;
    let mut out = RUNTIME
        .iter()
        .map(|&(path, name)| Ok((crate::qc::algebra::source(path)?, name)))
        .collect::<Result<Vec<_>, String>>()?;
    out.push((crate::qc::algebra::sources(JS_INTERP.source)?, "js-interp"));
    Ok(out)
}

pub fn load(vm: &mut Vm, sources: &[(String, &str)]) -> Result<(), String> {
    sources.iter().try_for_each(|(text, name)| load_source(vm, text, name))?;
    crate::qc::mix::call(vm, "es-realm-reset", &[]).map(drop)
}

fn load_source(vm: &mut Vm, text: &str, name: &str) -> Result<(), String> {
    let kind = format!("js-{name}");
    let proto = boot::cached(vm, &kind, text, |vm| boot::bootstrap(vm, text.as_bytes(), name))?;
    let f = vm.load(Box::new(proto));
    vm.call(f, &[]).map(drop).map_err(|e| crate::qc::mix::shown(vm, e))
}

fn node(b: &mut Blocks, tag: &str, kids: &[Ref]) -> Ref {
    let mut items = Vec::with_capacity(kids.len() + 1);
    items.push(b.string(tag.as_bytes()));
    items.extend_from_slice(kids);
    b.node_of(&items)
}

#[cfg(test)]
mod tests;

pub fn parse(b: &mut Blocks, src: &str, filename: &str) -> Result<Ref, String> {
    parse_with_mode(b, src, filename, false)
}

fn fmt_diags<E: std::fmt::Display>(filename: &str, diags: &[E]) -> String {
    diags.iter().map(|e| format!("{filename}: {e}")).collect::<Vec<_>>().join("\n")
}

pub fn parse_with_mode(b: &mut Blocks, src: &str, filename: &str, is_module: bool) -> Result<Ref, String> {
    let allocator = Allocator::default();
    let source_type = if is_module { SourceType::mjs() } else { SourceType::script() };
    let opts = ParseOptions { parse_regular_expression: true, ..ParseOptions::default() };
    let ret = Parser::new(&allocator, src, source_type).with_options(opts).parse();
    if !ret.diagnostics.is_empty() {
        return Err(fmt_diags(filename, &ret.diagnostics));
    }
    let sem = SemanticBuilder::new().with_check_syntax_error(true).build(&ret.program);
    if !sem.diagnostics.is_empty() {
        return Err(fmt_diags(filename, &sem.diagnostics));
    }
    let mut lower = Lower { b };
    let stmts = lower.stmts_with_directives(&ret.program.directives, &ret.program.body)?;
    Ok(lower.node("Script", &[stmts]))
}

pub fn source(vm: &mut Vm, src: &str, filename: &str) -> Result<Value, String> {
    source_with_mode(vm, src, filename, false)
}

pub fn source_with_mode(vm: &mut Vm, src: &str, filename: &str, is_module: bool) -> Result<Value, String> {
    let tree = parse_with_mode(&mut vm.blocks, src, filename, is_module)?;
    vm.adopt_syms();
    Ok(vm.block_value(tree))
}

struct Lower<'a> {
    b: &'a mut Blocks,
}

impl Lower<'_> {
    fn tag(&mut self, s: &str) -> Ref { self.b.string(s.as_bytes()) }
    fn flag(&mut self, v: bool) -> Ref { self.b.int(i64::from(v)) }
    fn node(&mut self, tag: &str, kids: &[Ref]) -> Ref { node(self.b, tag, kids) }
    fn list(&mut self, items: Vec<Ref>) -> Ref { self.b.node_of(&items) }
    fn opt_tag(&mut self, s: Option<&str>) -> Ref { s.map_or(Ref::NIL, |s| self.tag(s)) }
    fn priv_tag(&mut self, name: &str) -> Ref { self.tag(&format!("#{name}")) }

    fn opt_expr(&mut self, e: Option<&Expression<'_>>) -> Result<Ref, String> {
        e.map_or(Ok(Ref::NIL), |e| self.expr(e))
    }

    fn opt_stmt(&mut self, s: Option<&Statement<'_>>) -> Result<Ref, String> {
        s.map_or(Ok(Ref::NIL), |s| self.stmt(s))
    }

    fn stmts(&mut self, stmts: &[Statement<'_>]) -> Result<Ref, String> {
        let mut out = Vec::with_capacity(stmts.len());
        for s in stmts {
            out.push(self.stmt(s)?);
        }
        Ok(self.list(out))
    }

    fn stmts_with_directives(&mut self, dirs: &[oxc_ast::ast::Directive<'_>], stmts: &[Statement<'_>]) -> Result<Ref, String> {
        let mut out = Vec::with_capacity(dirs.len() + stmts.len());
        for d in dirs {
            let s = self.tag(d.directive.as_str());
            let lit = self.node("Str", &[s]);
            out.push(self.node("ExprStmt", &[lit]));
        }
        for s in stmts {
            out.push(self.stmt(s)?);
        }
        Ok(self.list(out))
    }

    fn fn_body(&mut self, body: Option<&FunctionBody<'_>>) -> Result<Ref, String> {
        match body {
            Some(fb) => self.stmts_with_directives(&fb.directives, &fb.statements),
            None => Ok(self.list(Vec::new())),
        }
    }

    fn fn_node(&mut self, tag: &str, f: &Function<'_>, keep_name: bool) -> Result<Ref, String> {
        let name = if keep_name { self.opt_tag(f.id.as_ref().map(|i| i.name.as_str())) } else { Ref::NIL };
        let params = self.params(&f.params.items, f.params.rest.as_deref())?;
        let body = self.fn_body(f.body.as_deref())?;
        let is_gen = self.flag(f.generator);
        let is_async = self.flag(f.r#async);
        Ok(self.node(tag, &[name, params, body, is_gen, is_async]))
    }

    fn member(&mut self, obj: Ref, prop: Ref, computed: bool, optional: bool) -> Ref {
        let comp = self.flag(computed);
        if optional {
            let opt = self.b.int(1);
            self.node("Member", &[obj, prop, comp, opt])
        } else {
            self.node("Member", &[obj, prop, comp])
        }
    }

    fn call_args(&mut self, args: &[Argument<'_>], err_msg: &str) -> Result<Ref, String> {
        let mut out = Vec::with_capacity(args.len());
        for a in args {
            match a {
                Argument::SpreadElement(sp) => {
                    let inner = self.expr(&sp.argument)?;
                    out.push(self.node("Spread", &[inner]));
                }
                other => {
                    let ex = other.as_expression().ok_or_else(|| err_msg.to_string())?;
                    out.push(self.expr(ex)?);
                }
            }
        }
        Ok(self.list(out))
    }

    fn call_node(&mut self, tag: &str, callee: &Expression<'_>, args: &[Argument<'_>], optional: bool) -> Result<Ref, String> {
        let c = self.expr(callee)?;
        let a = self.call_args(args, if tag == "New" { "js: unsupported new argument" } else { "js: unsupported call argument" })?;
        if optional {
            let opt = self.b.int(1);
            Ok(self.node(tag, &[c, a, opt]))
        } else {
            Ok(self.node(tag, &[c, a]))
        }
    }

    fn str_arr(&mut self, items: Vec<Ref>) -> Ref {
        let l = self.list(items);
        self.node("Array", &[l])
    }

    fn js_call(&mut self, callee: Ref, args: Vec<Ref>) -> Ref {
        let a = self.list(args);
        self.node("Call", &[callee, a])
    }

    fn stmt(&mut self, s: &Statement<'_>) -> Result<Ref, String> {
        match s {
            Statement::BlockStatement(blk) => {
                let body = self.stmts(&blk.body)?;
                Ok(self.node("Block", &[body]))
            }
            Statement::EmptyStatement(_)
            | Statement::DebuggerStatement(_)
            | Statement::ImportDeclaration(_)
            | Statement::ExportAllDeclaration(_)
            | Statement::ExportNamedDeclaration(_)
            | Statement::ExportFromDeclaration(_) => Ok(self.node("Empty", &[])),
            Statement::ExpressionStatement(es) => {
                let e = self.expr(&es.expression)?;
                Ok(self.node("ExprStmt", &[e]))
            }
            Statement::VariableDeclaration(d) => self.var_decl(d),
            Statement::IfStatement(iff) => {
                let test = self.expr(&iff.test)?;
                let cons = self.stmt(&iff.consequent)?;
                let alt = self.opt_stmt(iff.alternate.as_ref())?;
                Ok(self.node("If", &[test, cons, alt]))
            }
            Statement::WhileStatement(w) => {
                let test = self.expr(&w.test)?;
                let body = self.stmt(&w.body)?;
                Ok(self.node("While", &[test, body]))
            }
            Statement::DoWhileStatement(w) => {
                let body = self.stmt(&w.body)?;
                let test = self.expr(&w.test)?;
                Ok(self.node("DoWhile", &[body, test]))
            }
            Statement::ForStatement(f) => {
                let init = match &f.init {
                    Some(ForStatementInit::VariableDeclaration(d)) => self.var_decl(d)?,
                    Some(init) => self.opt_expr(init.as_expression())?,
                    None => Ref::NIL,
                };
                let test = self.opt_expr(f.test.as_ref())?;
                let update = self.opt_expr(f.update.as_ref())?;
                let body = self.stmt(&f.body)?;
                Ok(self.node("For", &[init, test, update, body]))
            }
            Statement::ForInStatement(f) => {
                let left = self.for_left(&f.left)?;
                let right = self.expr(&f.right)?;
                let body = self.stmt(&f.body)?;
                Ok(self.node("ForIn", &[left, right, body]))
            }
            Statement::ForOfStatement(f) => {
                let left = self.for_left(&f.left)?;
                let right = self.expr(&f.right)?;
                let body = self.stmt(&f.body)?;
                let is_await = self.flag(f.r#await);
                Ok(self.node("ForOf", &[left, right, body, is_await]))
            }
            Statement::SwitchStatement(sw) => {
                let disc = self.expr(&sw.discriminant)?;
                let mut cases = Vec::with_capacity(sw.cases.len());
                for c in &sw.cases {
                    let test = self.opt_expr(c.test.as_ref())?;
                    let cons = self.stmts(&c.consequent)?;
                    cases.push(self.node("Case", &[test, cons]));
                }
                let cases_ref = self.list(cases);
                Ok(self.node("Switch", &[disc, cases_ref]))
            }
            Statement::LabeledStatement(ls) => {
                let label = self.tag(ls.label.name.as_str());
                let body = self.stmt(&ls.body)?;
                Ok(self.node("Labeled", &[label, body]))
            }
            Statement::ReturnStatement(r) => {
                let arg = self.opt_expr(r.argument.as_ref())?;
                Ok(self.node("Return", &[arg]))
            }
            Statement::BreakStatement(br) => {
                let label = self.opt_tag(br.label.as_ref().map(|i| i.name.as_str()));
                Ok(self.node("Break", &[label]))
            }
            Statement::ContinueStatement(co) => {
                let label = self.opt_tag(co.label.as_ref().map(|i| i.name.as_str()));
                Ok(self.node("Continue", &[label]))
            }
            Statement::ThrowStatement(t) => {
                let arg = self.expr(&t.argument)?;
                Ok(self.node("Throw", &[arg]))
            }
            Statement::TryStatement(t) => {
                let block = self.stmts(&t.block.body)?;
                let (cp, cb) = match &t.handler {
                    Some(h) => {
                        let p = match &h.param {
                            Some(CatchParameter { pattern, .. }) => self.binding_pat(pattern)?,
                            None => Ref::NIL,
                        };
                        (p, self.stmts(&h.body.body)?)
                    }
                    None => (Ref::NIL, Ref::NIL),
                };
                let fin = match &t.finalizer {
                    Some(f) => self.stmts(&f.body)?,
                    None => Ref::NIL,
                };
                Ok(self.node("Try", &[block, cp, cb, fin]))
            }
            Statement::FunctionDeclaration(f) => self.fn_node("FuncDecl", f, true),
            Statement::ClassDeclaration(c) => {
                let cls = self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body)?;
                Ok(self.node("ClassDecl", &[cls]))
            }
            Statement::WithStatement(w) => {
                let obj = self.expr(&w.object)?;
                let body = self.stmt(&w.body)?;
                Ok(self.node("With", &[obj, body]))
            }
            Statement::ExportDeclaration(e) => match &e.declaration {
                Declaration::VariableDeclaration(d) => self.var_decl(d),
                Declaration::FunctionDeclaration(f) => self.fn_node("FuncDecl", f, true),
                Declaration::ClassDeclaration(c) => {
                    let cls = self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body)?;
                    Ok(self.node("ClassDecl", &[cls]))
                }
                _ => Ok(self.node("Empty", &[])),
            },
            Statement::ExportDefaultDeclaration(e) => match &e.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(f) => self.fn_node("FuncDecl", f, true),
                ExportDefaultDeclarationKind::ClassDeclaration(c) => {
                    let cls = self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body)?;
                    Ok(self.node("ClassDecl", &[cls]))
                }
                other => match other.as_expression() {
                    Some(ex) => {
                        let e = self.expr(ex)?;
                        Ok(self.node("ExprStmt", &[e]))
                    }
                    None => Ok(self.node("Empty", &[])),
                },
            },
            other => Err(format!("js: unsupported statement {:?}", std::mem::discriminant(other))),
        }
    }

    fn for_left(&mut self, left: &ForStatementLeft<'_>) -> Result<Ref, String> {
        match left {
            ForStatementLeft::VariableDeclaration(d) => self.var_decl(d),
            other => self.assign_target(other.as_assignment_target().ok_or("js: unsupported for-in/of target")?),
        }
    }

    fn var_decl(&mut self, decl: &VariableDeclaration<'_>) -> Result<Ref, String> {
        let kind = match decl.kind {
            VariableDeclarationKind::Var => "var",
            VariableDeclarationKind::Let => "let",
            VariableDeclarationKind::Const => "const",
            VariableDeclarationKind::Using => "using",
            VariableDeclarationKind::AwaitUsing => "await using",
        };
        let kind_ref = self.tag(kind);
        let mut decls = Vec::with_capacity(decl.declarations.len());
        for d in &decl.declarations {
            let pat = self.binding_pat(&d.id)?;
            let init = self.opt_expr(d.init.as_ref())?;
            decls.push(self.node("Declarator", &[pat, init]));
        }
        let decls_ref = self.list(decls);
        Ok(self.node("VarDecl", &[kind_ref, decls_ref]))
    }

    fn binding_pat(&mut self, pat: &BindingPattern<'_>) -> Result<Ref, String> {
        match pat {
            BindingPattern::BindingIdentifier(id) => Ok(self.tag(id.name.as_str())),
            BindingPattern::AssignmentPattern(ap) => {
                let left = self.binding_pat(&ap.left)?;
                let def = self.expr(&ap.right)?;
                Ok(self.node("DefaultPat", &[left, def]))
            }
            BindingPattern::ArrayPattern(arr) => {
                let mut elems = Vec::with_capacity(arr.elements.len());
                for el in &arr.elements {
                    elems.push(match el {
                        Some(p) => self.binding_pat(p)?,
                        None => Ref::NIL,
                    });
                }
                let rest = match &arr.rest {
                    Some(r) => self.binding_pat(&r.argument)?,
                    None => Ref::NIL,
                };
                let er = self.list(elems);
                Ok(self.node("ArrPat", &[er, rest]))
            }
            BindingPattern::ObjectPattern(obj) => {
                let mut props = Vec::with_capacity(obj.properties.len());
                for p in &obj.properties {
                    let (key, computed) = self.prop_key(&p.key, p.computed)?;
                    let val = self.binding_pat(&p.value)?;
                    let comp = self.flag(computed);
                    props.push(self.node("PropPat", &[key, val, comp]));
                }
                let rest = match &obj.rest {
                    Some(r) => self.binding_pat(&r.argument)?,
                    None => Ref::NIL,
                };
                let pr = self.list(props);
                Ok(self.node("ObjPat", &[pr, rest]))
            }
        }
    }

    fn params(&mut self, items: &[oxc_ast::ast::FormalParameter<'_>], rest: Option<&oxc_ast::ast::FormalParameterRest<'_>>) -> Result<Ref, String> {
        let mut out = Vec::with_capacity(items.len() + usize::from(rest.is_some()));
        for p in items {
            let pat = self.binding_pat(&p.pattern)?;
            out.push(match &p.initializer {
                Some(init) => {
                    let def = self.expr(init)?;
                    self.node("DefaultPat", &[pat, def])
                }
                None => pat,
            });
        }
        if let Some(r) = rest {
            let inner = self.binding_pat(&r.rest.argument)?;
            out.push(self.node("Rest", &[inner]));
        }
        Ok(self.list(out))
    }

    fn class_node(&mut self, name: Option<&str>, super_class: Option<&Expression<'_>>, elements: &[ClassElement<'_>]) -> Result<Ref, String> {
        let name_ref = self.opt_tag(name);
        let super_ref = self.opt_expr(super_class)?;
        let mut ctor = Ref::NIL;
        let mut members = Vec::new();
        for el in elements {
            match el {
                ClassElement::MethodDefinition(m) => {
                    let (key, computed) = self.prop_key(&m.key, m.computed)?;
                    let fn_node = self.fn_node("FuncExpr", &m.value, false)?;
                    let kind = match m.kind {
                        MethodDefinitionKind::Constructor => {
                            ctor = fn_node;
                            continue;
                        }
                        MethodDefinitionKind::Method => "method",
                        MethodDefinitionKind::Get => "get",
                        MethodDefinitionKind::Set => "set",
                    };
                    let kr = self.tag(kind);
                    let st = self.flag(m.r#static);
                    let cp = self.flag(computed);
                    members.push(self.node("MemberDef", &[kr, key, fn_node, st, cp]));
                }
                ClassElement::PropertyDefinition(p) => {
                    let (key, computed) = self.prop_key(&p.key, p.computed)?;
                    let val = self.opt_expr(p.value.as_ref())?;
                    let kr = self.tag("field");
                    let st = self.flag(p.r#static);
                    let cp = self.flag(computed);
                    members.push(self.node("MemberDef", &[kr, key, val, st, cp]));
                }
                ClassElement::StaticBlock(sb) => {
                    let body = self.stmts(&sb.body)?;
                    let kr = self.tag("static-block");
                    let one = self.b.int(1);
                    let zero = self.b.int(0);
                    members.push(self.node("MemberDef", &[kr, Ref::NIL, body, one, zero]));
                }
                other => return Err(format!("js: unsupported class element {:?}", std::mem::discriminant(other))),
            }
        }
        let mr = self.list(members);
        Ok(self.node("Class", &[name_ref, super_ref, ctor, mr]))
    }

    fn expr(&mut self, e: &Expression<'_>) -> Result<Ref, String> {
        match e {
            Expression::NumericLiteral(n) => {
                let v = n.value;
                let r = if v.fract() == 0.0 && v.is_finite() && !(v == 0.0 && v.is_sign_negative()) && v >= i64::MIN as f64 && v < i64::MAX as f64 {
                    self.b.int(v as i64)
                } else {
                    self.b.float(v)
                };
                Ok(self.node("Num", &[r]))
            }
            Expression::StringLiteral(s) => {
                let r = self.tag(s.value.as_str());
                Ok(self.node("Str", &[r]))
            }
            Expression::BooleanLiteral(bl) => {
                let r = self.flag(bl.value);
                Ok(self.node("Bool", &[r]))
            }
            Expression::NullLiteral(_) => Ok(self.node("Null", &[])),
            Expression::RegExpLiteral(re) => {
                let pat = self.tag(re.regex.pattern.text.as_str());
                let flags = self.tag(&re.regex.flags.to_string());
                Ok(self.node("RegExp", &[pat, flags]))
            }
            Expression::BigIntLiteral(bi) => {
                let s = self.tag(bi.value.as_str().trim_end_matches('n'));
                Ok(self.node("BigInt", &[s]))
            }
            Expression::PrivateFieldExpression(pf) => {
                let obj = self.expr(&pf.object)?;
                let prop = self.priv_tag(pf.field.name.as_str());
                Ok(self.member(obj, prop, false, pf.optional))
            }
            Expression::PrivateInExpression(pi) => {
                let prop = self.priv_tag(pi.left.name.as_str());
                let key = self.node("Str", &[prop]);
                let right = self.expr(&pi.right)?;
                let op = self.tag("in");
                Ok(self.node("Binary", &[op, key, right]))
            }
            Expression::AwaitExpression(aw) => {
                let arg = self.expr(&aw.argument)?;
                Ok(self.node("Await", &[arg]))
            }
            Expression::YieldExpression(yi) => {
                let arg = match &yi.argument {
                    Some(e) => self.expr(e)?,
                    None => {
                        let u = self.tag("undefined");
                        self.node("Ident", &[u])
                    }
                };
                let del = self.flag(yi.delegate);
                Ok(self.node("Yield", &[arg, del]))
            }
            Expression::ImportExpression(im) => {
                let src_e = self.expr(&im.source)?;
                let prom = self.tag("Promise");
                let resolve = self.tag("resolve");
                let prom_id = self.node("Ident", &[prom]);
                let callee = self.member(prom_id, resolve, false, false);
                Ok(self.js_call(callee, vec![src_e]))
            }
            Expression::ThisExpression(_) => Ok(self.node("This", &[])),
            Expression::Super(_) => Ok(self.node("Super", &[])),
            Expression::Identifier(id) => {
                let r = self.tag(id.name.as_str());
                Ok(self.node("Ident", &[r]))
            }
            Expression::ParenthesizedExpression(p) => self.expr(&p.expression),
            Expression::UnaryExpression(u) => {
                let op = match u.operator {
                    UnaryOperator::UnaryNegation => "-",
                    UnaryOperator::UnaryPlus => "+",
                    UnaryOperator::LogicalNot => "!",
                    UnaryOperator::BitwiseNot => "~",
                    UnaryOperator::Typeof => "typeof",
                    UnaryOperator::Void => "void",
                    UnaryOperator::Delete => "delete",
                };
                let op_ref = self.tag(op);
                let arg = self.expr(&u.argument)?;
                Ok(self.node("Unary", &[op_ref, arg]))
            }
            Expression::BinaryExpression(bin) => {
                let op = match bin.operator {
                    BinaryOperator::Addition => "+",
                    BinaryOperator::Subtraction => "-",
                    BinaryOperator::Multiplication => "*",
                    BinaryOperator::Division => "/",
                    BinaryOperator::Remainder => "%",
                    BinaryOperator::Exponential => "**",
                    BinaryOperator::StrictEquality => "===",
                    BinaryOperator::StrictInequality => "!==",
                    BinaryOperator::Equality => "==",
                    BinaryOperator::Inequality => "!=",
                    BinaryOperator::LessThan => "<",
                    BinaryOperator::LessEqualThan => "<=",
                    BinaryOperator::GreaterThan => ">",
                    BinaryOperator::GreaterEqualThan => ">=",
                    BinaryOperator::BitwiseAnd => "&",
                    BinaryOperator::BitwiseOR => "|",
                    BinaryOperator::BitwiseXOR => "^",
                    BinaryOperator::ShiftLeft => "<<",
                    BinaryOperator::ShiftRight => ">>",
                    BinaryOperator::ShiftRightZeroFill => ">>>",
                    BinaryOperator::In => "in",
                    BinaryOperator::Instanceof => "instanceof",
                };
                let op_ref = self.tag(op);
                let l = self.expr(&bin.left)?;
                let r = self.expr(&bin.right)?;
                Ok(self.node("Binary", &[op_ref, l, r]))
            }
            Expression::LogicalExpression(log) => {
                let op = match log.operator {
                    LogicalOperator::And => "&&",
                    LogicalOperator::Or => "||",
                    LogicalOperator::Coalesce => "??",
                };
                let op_ref = self.tag(op);
                let l = self.expr(&log.left)?;
                let r = self.expr(&log.right)?;
                Ok(self.node("Logical", &[op_ref, l, r]))
            }
            Expression::ConditionalExpression(c) => {
                let t = self.expr(&c.test)?;
                let cons = self.expr(&c.consequent)?;
                let alt = self.expr(&c.alternate)?;
                Ok(self.node("Cond", &[t, cons, alt]))
            }
            Expression::AssignmentExpression(a) => {
                let op = match a.operator {
                    AssignmentOperator::Assign => "=",
                    AssignmentOperator::Addition => "+=",
                    AssignmentOperator::Subtraction => "-=",
                    AssignmentOperator::Multiplication => "*=",
                    AssignmentOperator::Division => "/=",
                    AssignmentOperator::Remainder => "%=",
                    AssignmentOperator::Exponential => "**=",
                    AssignmentOperator::BitwiseAnd => "&=",
                    AssignmentOperator::BitwiseOR => "|=",
                    AssignmentOperator::BitwiseXOR => "^=",
                    AssignmentOperator::ShiftLeft => "<<=",
                    AssignmentOperator::ShiftRight => ">>=",
                    AssignmentOperator::ShiftRightZeroFill => ">>>=",
                    AssignmentOperator::LogicalAnd => "&&=",
                    AssignmentOperator::LogicalOr => "||=",
                    AssignmentOperator::LogicalNullish => "??=",
                };
                let op_ref = self.tag(op);
                let target = self.assign_target(&a.left)?;
                let val = self.expr(&a.right)?;
                Ok(self.node("Assign", &[op_ref, target, val]))
            }
            Expression::UpdateExpression(u) => {
                let op = self.tag(if u.operator == UpdateOperator::Increment { "++" } else { "--" });
                let prefix = self.flag(u.prefix);
                let arg = self.simple_assign_target(&u.argument)?;
                Ok(self.node("Update", &[op, prefix, arg]))
            }
            Expression::CallExpression(c) => self.call_node("Call", &c.callee, &c.arguments, c.optional),
            Expression::NewExpression(n) => self.call_node("New", &n.callee, &n.arguments, false),
            Expression::FunctionExpression(f) => self.fn_node("FuncExpr", f, true),
            Expression::ArrowFunctionExpression(a) => {
                let params = self.params(&a.params.items, a.params.rest.as_deref())?;
                let (body, eb) = match &a.body {
                    ArrowFunctionBody::FunctionBody(fb) => (self.stmts_with_directives(&fb.directives, &fb.statements)?, false),
                    other => (self.expr(other.as_expression().ok_or("js: unsupported arrow body")?)?, true),
                };
                let eb = self.flag(eb);
                let is_async = self.flag(a.r#async);
                Ok(self.node("Arrow", &[params, body, eb, is_async]))
            }
            Expression::ClassExpression(c) => self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body),
            Expression::ObjectExpression(obj) => {
                let mut props = Vec::with_capacity(obj.properties.len());
                for pk in &obj.properties {
                    match pk {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            let (key, computed) = self.prop_key(&p.key, p.computed)?;
                            let val = self.expr(&p.value)?;
                            let comp = self.flag(computed);
                            let kind = self.tag(match p.kind {
                                PropertyKind::Init => "init",
                                PropertyKind::Get => "get",
                                PropertyKind::Set => "set",
                            });
                            props.push(self.node("Prop", &[key, val, comp, kind]));
                        }
                        ObjectPropertyKind::SpreadProperty(sp) => {
                            let inner = self.expr(&sp.argument)?;
                            props.push(self.node("SpreadProp", &[inner]));
                        }
                    }
                }
                let pr = self.list(props);
                Ok(self.node("Object", &[pr]))
            }
            Expression::ArrayExpression(arr) => {
                let mut elems = Vec::with_capacity(arr.elements.len());
                for el in &arr.elements {
                    elems.push(match el {
                        ArrayExpressionElement::Elision(_) => self.node("Hole", &[]),
                        ArrayExpressionElement::SpreadElement(sp) => {
                            let inner = self.expr(&sp.argument)?;
                            self.node("Spread", &[inner])
                        }
                        other => self.expr(other.as_expression().ok_or("js: unsupported array element")?)?,
                    });
                }
                Ok(self.str_arr(elems))
            }
            Expression::StaticMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.tag(m.property.name.as_str());
                Ok(self.member(obj, prop, false, m.optional))
            }
            Expression::ComputedMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.expr(&m.expression)?;
                Ok(self.member(obj, prop, true, m.optional))
            }
            Expression::TemplateLiteral(tl) => {
                let mut parts = Vec::with_capacity(tl.quasis.len() + tl.expressions.len());
                for (i, q) in tl.quasis.iter().enumerate() {
                    let sr = self.tag(q.value.cooked.as_ref().map(|c| c.as_str()).unwrap_or(q.value.raw.as_str()));
                    parts.push(self.node("Str", &[sr]));
                    if let Some(ex) = tl.expressions.get(i) {
                        parts.push(self.expr(ex)?);
                    }
                }
                let pr = self.list(parts);
                Ok(self.node("Template", &[pr]))
            }
            Expression::TaggedTemplateExpression(tt) => self.tagged_template(tt),
            Expression::SequenceExpression(seq) => {
                let mut exprs = Vec::with_capacity(seq.expressions.len());
                for ex in &seq.expressions {
                    exprs.push(self.expr(ex)?);
                }
                let er = self.list(exprs);
                Ok(self.node("Seq", &[er]))
            }
            Expression::ChainExpression(ch) => {
                let inner = match &ch.expression {
                    ChainElement::CallExpression(c) => self.call_node("Call", &c.callee, &c.arguments, c.optional)?,
                    ChainElement::StaticMemberExpression(m) => {
                        let obj = self.expr(&m.object)?;
                        let prop = self.tag(m.property.name.as_str());
                        self.member(obj, prop, false, m.optional)
                    }
                    ChainElement::ComputedMemberExpression(m) => {
                        let obj = self.expr(&m.object)?;
                        let prop = self.expr(&m.expression)?;
                        self.member(obj, prop, true, m.optional)
                    }
                    ChainElement::PrivateFieldExpression(pf) => {
                        let obj = self.expr(&pf.object)?;
                        let prop = self.priv_tag(pf.field.name.as_str());
                        self.member(obj, prop, false, pf.optional)
                    }
                    _ => return Err("js: unsupported chain expression".into()),
                };
                Ok(self.node("Chain", &[inner]))
            }
            Expression::NewTarget(_) => {
                let nr = self.tag("new.target");
                Ok(self.node("Meta", &[nr]))
            }
            Expression::ImportMeta(_) => {
                let nr = self.tag("import.meta");
                Ok(self.node("Meta", &[nr]))
            }
            other => Err(format!("js: unsupported expression {:?}", std::mem::discriminant(other))),
        }
    }

    fn tagged_template(&mut self, tt: &oxc_ast::ast::TaggedTemplateExpression<'_>) -> Result<Ref, String> {
        let callee = self.expr(&tt.tag)?;
        let mut cooked = Vec::with_capacity(tt.quasi.quasis.len());
        let mut raw = Vec::with_capacity(tt.quasi.quasis.len());
        for q in &tt.quasi.quasis {
            cooked.push(match &q.value.cooked {
                Some(c) => {
                    let s = self.tag(c.as_str());
                    self.node("Str", &[s])
                }
                None => {
                    let u = self.tag("undefined");
                    self.node("Ident", &[u])
                }
            });
            let r = self.tag(q.value.raw.as_str());
            raw.push(self.node("Str", &[r]));
        }
        let cooked_arr = self.str_arr(cooked);
        let raw_arr = self.str_arr(raw);
        let obj_id = self.tag("Object");
        let obj_node = self.node("Ident", &[obj_id]);
        let freeze_key = self.tag("freeze");
        let obj_freeze = self.member(obj_node, freeze_key, false, false);
        let frozen_raw = self.js_call(obj_freeze, vec![raw_arr]);
        let def_prop_key = self.tag("defineProperty");
        let obj_def_prop = self.member(obj_node, def_prop_key, false, false);
        let raw_key = self.tag("raw");
        let raw_key_str = self.node("Str", &[raw_key]);
        let val_key = self.tag("value");
        let init_kind = self.tag("init");
        let zero = self.b.int(0);
        let val_prop = self.node("Prop", &[val_key, frozen_raw, zero, init_kind]);
        let desc_props = self.list(vec![val_prop]);
        let desc_obj = self.node("Object", &[desc_props]);
        let with_raw = self.js_call(obj_def_prop, vec![cooked_arr, raw_key_str, desc_obj]);
        let tmpl_obj = self.js_call(obj_freeze, vec![with_raw]);
        let mut args = Vec::with_capacity(1 + tt.quasi.expressions.len());
        args.push(tmpl_obj);
        for ex in &tt.quasi.expressions {
            args.push(self.expr(ex)?);
        }
        Ok(self.js_call(callee, args))
    }

    fn prop_key(&mut self, key: &PropertyKey<'_>, computed: bool) -> Result<(Ref, bool), String> {
        if computed {
            return Ok((self.expr(key.as_expression().ok_or("js: unsupported computed property key")?)?, true));
        }
        match key {
            PropertyKey::StaticIdentifier(id) => Ok((self.tag(id.name.as_str()), false)),
            PropertyKey::PrivateIdentifier(id) => Ok((self.priv_tag(id.name.as_str()), false)),
            PropertyKey::StringLiteral(s) => Ok((self.tag(s.value.as_str()), false)),
            PropertyKey::NumericLiteral(n) => Ok((self.tag(&n.value.to_string()), false)),
            PropertyKey::BigIntLiteral(bi) => Ok((self.tag(bi.value.as_str().trim_end_matches('n')), false)),
            other => Err(format!("js: unsupported property key {:?}", std::mem::discriminant(other))),
        }
    }

    fn assign_target(&mut self, t: &AssignmentTarget<'_>) -> Result<Ref, String> {
        match t {
            AssignmentTarget::AssignmentTargetIdentifier(id) => {
                let r = self.tag(id.name.as_str());
                Ok(self.node("Ident", &[r]))
            }
            AssignmentTarget::StaticMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.tag(m.property.name.as_str());
                Ok(self.member(obj, prop, false, false))
            }
            AssignmentTarget::ComputedMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.expr(&m.expression)?;
                Ok(self.member(obj, prop, true, false))
            }
            AssignmentTarget::PrivateFieldExpression(pf) => {
                let obj = self.expr(&pf.object)?;
                let prop = self.priv_tag(pf.field.name.as_str());
                Ok(self.member(obj, prop, false, false))
            }
            AssignmentTarget::ArrayAssignmentTarget(arr) => {
                let mut elems = Vec::with_capacity(arr.elements.len());
                for el in &arr.elements {
                    elems.push(match el {
                        Some(mp) => self.maybe_default_target(mp)?,
                        None => Ref::NIL,
                    });
                }
                let rest = match &arr.rest {
                    Some(r) => self.assign_target(&r.target)?,
                    None => Ref::NIL,
                };
                let er = self.list(elems);
                Ok(self.node("ArrTarget", &[er, rest]))
            }
            AssignmentTarget::ObjectAssignmentTarget(obj) => {
                let mut props = Vec::with_capacity(obj.properties.len());
                for p in &obj.properties {
                    match p {
                        AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(pi) => {
                            let key = self.tag(pi.binding.name.as_str());
                            let val = self.node("Ident", &[key]);
                            let def = self.opt_expr(pi.init.as_ref())?;
                            let zero = self.b.int(0);
                            props.push(self.node("PropTarget", &[key, val, zero, def]));
                        }
                        AssignmentTargetProperty::AssignmentTargetPropertyProperty(pp) => {
                            let (key, comp) = self.prop_key(&pp.name, pp.computed)?;
                            let val = self.maybe_default_target(&pp.binding)?;
                            let cr = self.flag(comp);
                            props.push(self.node("PropTarget", &[key, val, cr, Ref::NIL]));
                        }
                    }
                }
                let rest = match &obj.rest {
                    Some(r) => self.assign_target(&r.target)?,
                    None => Ref::NIL,
                };
                let pr = self.list(props);
                Ok(self.node("ObjTarget", &[pr, rest]))
            }
            other => Err(format!("js: unsupported assign target {:?}", std::mem::discriminant(other))),
        }
    }

    fn maybe_default_target(&mut self, t: &AssignmentTargetMaybeDefault<'_>) -> Result<Ref, String> {
        match t {
            AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(d) => {
                let left = self.assign_target(&d.binding)?;
                let def = self.expr(&d.init)?;
                Ok(self.node("DefaultTarget", &[left, def]))
            }
            other => self.assign_target(other.as_assignment_target().ok_or("js: unsupported default target")?),
        }
    }

    fn simple_assign_target(&mut self, t: &SimpleAssignmentTarget<'_>) -> Result<Ref, String> {
        match t {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                let r = self.tag(id.name.as_str());
                Ok(self.node("Ident", &[r]))
            }
            SimpleAssignmentTarget::StaticMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.tag(m.property.name.as_str());
                Ok(self.member(obj, prop, false, false))
            }
            SimpleAssignmentTarget::ComputedMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.expr(&m.expression)?;
                Ok(self.member(obj, prop, true, false))
            }
            SimpleAssignmentTarget::PrivateFieldExpression(pf) => {
                let obj = self.expr(&pf.object)?;
                let prop = self.priv_tag(pf.field.name.as_str());
                Ok(self.member(obj, prop, false, false))
            }
            other => Err(format!("js: unsupported update target {:?}", std::mem::discriminant(other))),
        }
    }
}
