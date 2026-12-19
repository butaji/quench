//! JavaScript front end: parses and checks early errors using `oxc_parser` + `oxc_semantic`, then
//! lowers the AST directly into QuenchCode `Blocks` using clean ECMA-262 semantic production tags
//! consumed by `qc/js-interp.qc`.

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrayExpressionElement, ArrowFunctionBody, AssignmentOperator, AssignmentTarget,
    AssignmentTargetProperty, BinaryOperator, BindingPattern, CatchParameter, ClassElement,
    Declaration, Expression, ForStatementInit, ForStatementLeft, LogicalOperator, MethodDefinitionKind,
    ObjectPropertyKind, PropertyKey, PropertyKind, SimpleAssignmentTarget, Statement, UnaryOperator,
    UpdateOperator, VariableDeclarationKind,
};
use oxc_parser::{ParseOptions, Parser};
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;

use crate::block::{Blocks, Ref};
use crate::value::Value;
use crate::vm::Vm;

use crate::qc::boot;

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

/// The runtime's sources as they are on disk (each checked pure on read), then the interpreter's,
/// with the chunk name of each, in load order.
pub fn sources() -> Result<Vec<(String, &'static str)>, String> {
    use crate::qc::mix::project::JS_INTERP;
    let mut out = RUNTIME.iter().map(|&(path, name)| Ok((crate::qc::algebra::source(path)?, name))).collect::<Result<Vec<_>, String>>()?;
    out.push((crate::qc::algebra::sources(JS_INTERP.source)?, "js-interp"));
    Ok(out)
}

/// Loads `sources` (from `sources()`) into `vm`, in order, then resets the realm so all modules install.
pub fn load(vm: &mut Vm, sources: &[(String, &str)]) -> Result<(), String> {
    sources.iter().try_for_each(|(text, name)| load_source(vm, text, name))?;
    crate::qc::mix::call(vm, "es-realm-reset", &[]).map(drop)
}

/// Runs one runtime source, its prototype from the compile cache (`boot::cached`) when its image was written.
fn load_source(vm: &mut Vm, text: &str, name: &str) -> Result<(), String> {
    let kind = format!("js-{name}");
    let proto = boot::cached(vm, &kind, text, |vm| boot::bootstrap(vm, text.as_bytes(), name))?;
    let f = vm.load(Box::new(proto));
    vm.call(f, &[]).map(drop).map_err(|e| crate::qc::mix::shown(vm, e))
}

/// The node `(tag kids...)` in `b`: the shape every lowering here builds.
fn node(b: &mut Blocks, tag: &str, kids: &[Ref]) -> Ref {
    let mut items = Vec::with_capacity(kids.len() + 1);
    items.push(b.string(tag.as_bytes()));
    items.extend_from_slice(kids);
    b.node_of(&items)
}

#[cfg(test)]
mod tests;

/// Parses `src` as a classic JS script (supports sloppy and `"use strict"`), checks syntax and
/// semantic early errors via `oxc_semantic`, and lowers the AST into `Blocks`.
pub fn parse(b: &mut Blocks, src: &str, filename: &str) -> Result<Ref, String> {
    parse_with_mode(b, src, filename, false)
}

/// Parses `src` as a script (`is_module = false`) or ES module (`is_module = true`), checks
/// syntax and semantic early errors via `oxc_semantic`, and lowers the AST into `Blocks`.
pub fn parse_with_mode(b: &mut Blocks, src: &str, filename: &str, is_module: bool) -> Result<Ref, String> {
    let allocator = Allocator::default();
    let source_type = if is_module { SourceType::mjs() } else { SourceType::script() };
    let ret = Parser::new(&allocator, src, source_type)
        .with_options(ParseOptions {
            parse_regular_expression: true,
            ..ParseOptions::default()
        })
        .parse();
    if !ret.diagnostics.is_empty() {
        let msgs: Vec<String> = ret.diagnostics.iter().map(|e| format!("{filename}: {e}")).collect();
        return Err(msgs.join("\n"));
    }
    let sem = SemanticBuilder::new().with_check_syntax_error(true).build(&ret.program);
    if !sem.diagnostics.is_empty() {
        let msgs: Vec<String> = sem.diagnostics.iter().map(|e| format!("{filename}: {e}")).collect();
        return Err(msgs.join("\n"));
    }
    let mut lower = Lower { b };
    let stmts = lower.stmts_with_directives(&ret.program.directives, &ret.program.body)?;
    Ok(lower.node("Script", &[stmts]))
}

/// Parses `src` into the VM's Block store and adopts symbols so `qc/js-interp.qc` can read it.
pub fn source(vm: &mut Vm, src: &str, filename: &str) -> Result<Value, String> {
    source_with_mode(vm, src, filename, false)
}

/// Parses `src` in script or module mode into the VM's Block store and adopts symbols.
pub fn source_with_mode(vm: &mut Vm, src: &str, filename: &str, is_module: bool) -> Result<Value, String> {
    let tree = parse_with_mode(&mut vm.blocks, src, filename, is_module)?;
    vm.adopt_syms();
    Ok(vm.block_value(tree))
}

struct Lower<'a> {
    b: &'a mut Blocks,
}

impl Lower<'_> {
    fn tag(&mut self, s: &str) -> Ref {
        self.b.string(s.as_bytes())
    }

    fn node(&mut self, tag: &str, kids: &[Ref]) -> Ref {
        node(self.b, tag, kids)
    }

    fn list(&mut self, items: Vec<Ref>) -> Ref {
        self.b.node_of(&items)
    }

    fn stmts(&mut self, stmts: &[Statement<'_>]) -> Result<Ref, String> {
        let mut out = Vec::with_capacity(stmts.len());
        for s in stmts {
            out.push(self.stmt(s)?);
        }
        Ok(self.list(out))
    }

    fn stmts_with_directives(&mut self, directives: &[oxc_ast::ast::Directive<'_>], stmts: &[Statement<'_>]) -> Result<Ref, String> {
        let mut out = Vec::with_capacity(directives.len() + stmts.len());
        for d in directives {
            let s = self.tag(d.directive.as_str());
            let lit = self.node("Str", &[s]);
            out.push(self.node("ExprStmt", &[lit]));
        }
        for s in stmts {
            out.push(self.stmt(s)?);
        }
        Ok(self.list(out))
    }

    fn stmt(&mut self, s: &Statement<'_>) -> Result<Ref, String> {
        match s {
            Statement::BlockStatement(blk) => {
                let body = self.stmts(&blk.body)?;
                Ok(self.node("Block", &[body]))
            }
            Statement::EmptyStatement(_) | Statement::DebuggerStatement(_) => Ok(self.node("Empty", &[])),
            Statement::ExpressionStatement(es) => {
                let e = self.expr(&es.expression)?;
                Ok(self.node("ExprStmt", &[e]))
            }
            Statement::VariableDeclaration(decl) => self.var_decl(decl),
            Statement::IfStatement(iff) => {
                let test = self.expr(&iff.test)?;
                let cons = self.stmt(&iff.consequent)?;
                let alt = match &iff.alternate {
                    Some(a) => self.stmt(a)?,
                    None => Ref::NIL,
                };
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
                    Some(init) => match init.as_expression() {
                        Some(e) => self.expr(e)?,
                        None => Ref::NIL,
                    },
                    None => Ref::NIL,
                };
                let test = match &f.test {
                    Some(e) => self.expr(e)?,
                    None => Ref::NIL,
                };
                let update = match &f.update {
                    Some(e) => self.expr(e)?,
                    None => Ref::NIL,
                };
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
                let is_await = self.b.int(i64::from(f.r#await));
                Ok(self.node("ForOf", &[left, right, body, is_await]))
            }
            Statement::SwitchStatement(sw) => {
                let disc = self.expr(&sw.discriminant)?;
                let mut cases = Vec::with_capacity(sw.cases.len());
                for c in &sw.cases {
                    let test = match &c.test {
                        Some(t) => self.expr(t)?,
                        None => Ref::NIL,
                    };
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
                let arg = match &r.argument {
                    Some(e) => self.expr(e)?,
                    None => Ref::NIL,
                };
                Ok(self.node("Return", &[arg]))
            }
            Statement::BreakStatement(br) => {
                let label = match &br.label {
                    Some(id) => self.tag(id.name.as_str()),
                    None => Ref::NIL,
                };
                Ok(self.node("Break", &[label]))
            }
            Statement::ContinueStatement(co) => {
                let label = match &co.label {
                    Some(id) => self.tag(id.name.as_str()),
                    None => Ref::NIL,
                };
                Ok(self.node("Continue", &[label]))
            }
            Statement::ThrowStatement(t) => {
                let arg = self.expr(&t.argument)?;
                Ok(self.node("Throw", &[arg]))
            }
            Statement::TryStatement(t) => {
                let block = self.stmts(&t.block.body)?;
                let (catch_param, catch_body) = match &t.handler {
                    Some(h) => {
                        let p = match &h.param {
                            Some(CatchParameter { pattern, .. }) => self.binding_pat(pattern)?,
                            None => Ref::NIL,
                        };
                        let cb = self.stmts(&h.body.body)?;
                        (p, cb)
                    }
                    None => (Ref::NIL, Ref::NIL),
                };
                let finally_body = match &t.finalizer {
                    Some(fin) => self.stmts(&fin.body)?,
                    None => Ref::NIL,
                };
                Ok(self.node("Try", &[block, catch_param, catch_body, finally_body]))
            }
            Statement::FunctionDeclaration(f) => {
                let name = match &f.id {
                    Some(id) => self.tag(id.name.as_str()),
                    None => Ref::NIL,
                };
                let params = self.params(&f.params.items, f.params.rest.as_deref())?;
                let body = match &f.body {
                    Some(fb) => self.stmts_with_directives(&fb.directives, &fb.statements)?,
                    None => self.list(Vec::new()),
                };
                let is_gen = self.b.int(i64::from(f.generator));
                let is_async = self.b.int(i64::from(f.r#async));
                Ok(self.node("FuncDecl", &[name, params, body, is_gen, is_async]))
            }
            Statement::ClassDeclaration(c) => {
                let cls = self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body)?;
                Ok(self.node("ClassDecl", &[cls]))
            }
            Statement::WithStatement(w) => {
                let obj = self.expr(&w.object)?;
                let body = self.stmt(&w.body)?;
                Ok(self.node("With", &[obj, body]))
            }
            Statement::ImportDeclaration(_) | Statement::ExportAllDeclaration(_) => {
                Ok(self.node("Empty", &[]))
            }
            Statement::ExportNamedDeclaration(_) | Statement::ExportFromDeclaration(_) => {
                Ok(self.node("Empty", &[]))
            }
            Statement::ExportDeclaration(e) => match &e.declaration {
                Declaration::VariableDeclaration(d) => self.var_decl(d),
                Declaration::FunctionDeclaration(f) => {
                    let name = match &f.id {
                        Some(id) => self.tag(id.name.as_str()),
                        None => Ref::NIL,
                    };
                    let params = self.params(&f.params.items, f.params.rest.as_deref())?;
                    let body = match &f.body {
                        Some(fb) => self.stmts_with_directives(&fb.directives, &fb.statements)?,
                        None => self.list(Vec::new()),
                    };
                    let is_gen = self.b.int(i64::from(f.generator));
                    let is_async = self.b.int(i64::from(f.r#async));
                    Ok(self.node("FuncDecl", &[name, params, body, is_gen, is_async]))
                }
                Declaration::ClassDeclaration(c) => {
                    let cls = self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body)?;
                    Ok(self.node("ClassDecl", &[cls]))
                }
                _ => Ok(self.node("Empty", &[])),
            },
            Statement::ExportDefaultDeclaration(e) => match &e.declaration {
                oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                    let name = match &f.id {
                        Some(id) => self.tag(id.name.as_str()),
                        None => Ref::NIL,
                    };
                    let params = self.params(&f.params.items, f.params.rest.as_deref())?;
                    let body = match &f.body {
                        Some(fb) => self.stmts_with_directives(&fb.directives, &fb.statements)?,
                        None => self.list(Vec::new()),
                    };
                    let is_gen = self.b.int(i64::from(f.generator));
                    let is_async = self.b.int(i64::from(f.r#async));
                    Ok(self.node("FuncDecl", &[name, params, body, is_gen, is_async]))
                }
                oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(c) => {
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
            other => match other.as_assignment_target() {
                Some(t) => self.assign_target(t),
                None => Err("js: unsupported for-in/of target".into()),
            },
        }
    }

    fn var_decl(&mut self, decl: &oxc_ast::ast::VariableDeclaration<'_>) -> Result<Ref, String> {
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
            let init = match &d.init {
                Some(e) => self.expr(e)?,
                None => Ref::NIL,
            };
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
                    match el {
                        Some(p) => elems.push(self.binding_pat(p)?),
                        None => elems.push(Ref::NIL),
                    }
                }
                let rest = match &arr.rest {
                    Some(r) => self.binding_pat(&r.argument)?,
                    None => Ref::NIL,
                };
                let elems_ref = self.list(elems);
                Ok(self.node("ArrPat", &[elems_ref, rest]))
            }
            BindingPattern::ObjectPattern(obj) => {
                let mut props = Vec::with_capacity(obj.properties.len());
                for p in &obj.properties {
                    let (key, computed) = self.prop_key(&p.key, p.computed)?;
                    let val = self.binding_pat(&p.value)?;
                    let comp = self.b.int(i64::from(computed));
                    props.push(self.node("PropPat", &[key, val, comp]));
                }
                let rest = match &obj.rest {
                    Some(r) => self.binding_pat(&r.argument)?,
                    None => Ref::NIL,
                };
                let props_ref = self.list(props);
                Ok(self.node("ObjPat", &[props_ref, rest]))
            }
        }
    }

    fn params(
        &mut self,
        items: &[oxc_ast::ast::FormalParameter<'_>],
        rest: Option<&oxc_ast::ast::FormalParameterRest<'_>>,
    ) -> Result<Ref, String> {
        let mut out = Vec::with_capacity(items.len() + usize::from(rest.is_some()));
        for p in items {
            let pat = self.binding_pat(&p.pattern)?;
            if let Some(init) = &p.initializer {
                let def = self.expr(init)?;
                out.push(self.node("DefaultPat", &[pat, def]));
            } else {
                out.push(pat);
            }
        }
        if let Some(r) = rest {
            let inner = self.binding_pat(&r.rest.argument)?;
            out.push(self.node("Rest", &[inner]));
        }
        Ok(self.list(out))
    }

    fn class_node(
        &mut self,
        name: Option<&str>,
        super_class: Option<&Expression<'_>>,
        elements: &[ClassElement<'_>],
    ) -> Result<Ref, String> {
        let name_ref = match name {
            Some(n) => self.tag(n),
            None => Ref::NIL,
        };
        let super_ref = match super_class {
            Some(sc) => self.expr(sc)?,
            None => Ref::NIL,
        };
        let mut ctor = Ref::NIL;
        let mut members = Vec::new();
        for el in elements {
            match el {
                ClassElement::MethodDefinition(m) => {
                    let (key, computed) = self.prop_key(&m.key, m.computed)?;
                    let params = self.params(&m.value.params.items, m.value.params.rest.as_deref())?;
                    let body = match &m.value.body {
                        Some(fb) => self.stmts_with_directives(&fb.directives, &fb.statements)?,
                        None => self.list(Vec::new()),
                    };
                    let is_gen = self.b.int(i64::from(m.value.generator));
                    let is_async = self.b.int(i64::from(m.value.r#async));
                    let fn_node = self.node("FuncExpr", &[Ref::NIL, params, body, is_gen, is_async]);
                    let kind = match m.kind {
                        MethodDefinitionKind::Constructor => {
                            ctor = fn_node;
                            continue;
                        }
                        MethodDefinitionKind::Method => "method",
                        MethodDefinitionKind::Get => "get",
                        MethodDefinitionKind::Set => "set",
                    };
                    let kind_ref = self.tag(kind);
                    let is_static = self.b.int(i64::from(m.r#static));
                    let comp = self.b.int(i64::from(computed));
                    members.push(self.node("MemberDef", &[kind_ref, key, fn_node, is_static, comp]));
                }
                ClassElement::PropertyDefinition(p) => {
                    let (key, computed) = self.prop_key(&p.key, p.computed)?;
                    let val = match &p.value {
                        Some(e) => self.expr(e)?,
                        None => Ref::NIL,
                    };
                    let kind_ref = self.tag("field");
                    let is_static = self.b.int(i64::from(p.r#static));
                    let comp = self.b.int(i64::from(computed));
                    members.push(self.node("MemberDef", &[kind_ref, key, val, is_static, comp]));
                }
                ClassElement::StaticBlock(sb) => {
                    let body = self.stmts(&sb.body)?;
                    let kind_ref = self.tag("static-block");
                    let one = self.b.int(1);
                    let zero = self.b.int(0);
                    members.push(self.node("MemberDef", &[kind_ref, Ref::NIL, body, one, zero]));
                }
                other => return Err(format!("js: unsupported class element {:?}", std::mem::discriminant(other))),
            }
        }
        let members_ref = self.list(members);
        Ok(self.node("Class", &[name_ref, super_ref, ctor, members_ref]))
    }

    fn expr(&mut self, e: &Expression<'_>) -> Result<Ref, String> {
        match e {
            Expression::NumericLiteral(n) => {
                let v = n.value;
                let r = if v.fract() == 0.0
                    && v.is_finite()
                    && !(v == 0.0 && v.is_sign_negative())
                    && v >= i64::MIN as f64
                    && v < (i64::MAX as f64)
                {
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
                let r = self.b.int(i64::from(bl.value));
                Ok(self.node("Bool", &[r]))
            }
            Expression::NullLiteral(_) => Ok(self.node("Null", &[])),
            Expression::RegExpLiteral(re) => {
                let pat = self.tag(re.regex.pattern.text.as_str());
                let flags = self.tag(&re.regex.flags.to_string());
                Ok(self.node("RegExp", &[pat, flags]))
            }
            Expression::BigIntLiteral(bi) => {
                let raw = bi.value.as_str().trim_end_matches('n');
                let s = self.tag(raw);
                Ok(self.node("BigInt", &[s]))
            }
            Expression::PrivateFieldExpression(pf) => {
                let obj = self.expr(&pf.object)?;
                let key_name = format!("#{}", pf.field.name.as_str());
                let prop = self.tag(&key_name);
                let zero = self.b.int(0);
                Ok(self.node("Member", &[obj, prop, zero]))
            }
            Expression::PrivateInExpression(pi) => {
                let key_name = format!("#{}", pi.left.name.as_str());
                let prop = self.tag(&key_name);
                let key_node = self.node("Str", &[prop]);
                let right = self.expr(&pi.right)?;
                let op = self.tag("in");
                Ok(self.node("Binary", &[op, key_node, right]))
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
                let del = self.b.int(i64::from(yi.delegate));
                Ok(self.node("Yield", &[arg, del]))
            }
            Expression::ImportExpression(im) => {
                let src_e = self.expr(&im.source)?;
                let prom = self.tag("Promise");
                let resolve = self.tag("resolve");
                let zero = self.b.int(0);
                let prom_id = self.node("Ident", &[prom]);
                let callee = self.node("Member", &[prom_id, resolve, zero]);
                let args = self.list(vec![src_e]);
                Ok(self.node("Call", &[callee, args]))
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
                let test = self.expr(&c.test)?;
                let cons = self.expr(&c.consequent)?;
                let alt = self.expr(&c.alternate)?;
                Ok(self.node("Cond", &[test, cons, alt]))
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
                let op = match u.operator {
                    UpdateOperator::Increment => "++",
                    UpdateOperator::Decrement => "--",
                };
                let op_ref = self.tag(op);
                let prefix = self.b.int(i64::from(u.prefix));
                let arg = self.simple_assign_target(&u.argument)?;
                Ok(self.node("Update", &[op_ref, prefix, arg]))
            }
            Expression::CallExpression(c) => {
                let callee = self.expr(&c.callee)?;
                let mut args = Vec::with_capacity(c.arguments.len());
                for a in &c.arguments {
                    match a {
                        oxc_ast::ast::Argument::SpreadElement(sp) => {
                            let inner = self.expr(&sp.argument)?;
                            args.push(self.node("Spread", &[inner]));
                        }
                        other => match other.as_expression() {
                            Some(ex) => args.push(self.expr(ex)?),
                            None => return Err("js: unsupported call argument".into()),
                        },
                    }
                }
                let args_ref = self.list(args);
                if c.optional {
                    let opt = self.b.int(1);
                    Ok(self.node("Call", &[callee, args_ref, opt]))
                } else {
                    Ok(self.node("Call", &[callee, args_ref]))
                }
            }
            Expression::NewExpression(n) => {
                let callee = self.expr(&n.callee)?;
                let mut args = Vec::with_capacity(n.arguments.len());
                for a in &n.arguments {
                    match a {
                        oxc_ast::ast::Argument::SpreadElement(sp) => {
                            let inner = self.expr(&sp.argument)?;
                            args.push(self.node("Spread", &[inner]));
                        }
                        other => match other.as_expression() {
                            Some(ex) => args.push(self.expr(ex)?),
                            None => return Err("js: unsupported new argument".into()),
                        },
                    }
                }
                let args_ref = self.list(args);
                Ok(self.node("New", &[callee, args_ref]))
            }
            Expression::FunctionExpression(f) => {
                let name = match &f.id {
                    Some(id) => self.tag(id.name.as_str()),
                    None => Ref::NIL,
                };
                let params = self.params(&f.params.items, f.params.rest.as_deref())?;
                let body = match &f.body {
                    Some(fb) => self.stmts_with_directives(&fb.directives, &fb.statements)?,
                    None => self.list(Vec::new()),
                };
                let is_gen = self.b.int(i64::from(f.generator));
                let is_async = self.b.int(i64::from(f.r#async));
                Ok(self.node("FuncExpr", &[name, params, body, is_gen, is_async]))
            }
            Expression::ArrowFunctionExpression(a) => {
                let params = self.params(&a.params.items, a.params.rest.as_deref())?;
                let (body, expr_body) = match &a.body {
                    ArrowFunctionBody::FunctionBody(fb) => (self.stmts_with_directives(&fb.directives, &fb.statements)?, 0),
                    other => match other.as_expression() {
                        Some(ex) => (self.expr(ex)?, 1),
                        None => return Err("js: unsupported arrow body".into()),
                    },
                };
                let eb = self.b.int(expr_body);
                let is_async = self.b.int(i64::from(a.r#async));
                Ok(self.node("Arrow", &[params, body, eb, is_async]))
            }
            Expression::ClassExpression(c) => {
                self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body)
            }
            Expression::ObjectExpression(obj) => {
                let mut props = Vec::with_capacity(obj.properties.len());
                for pk in &obj.properties {
                    match pk {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            let (key, computed) = self.prop_key(&p.key, p.computed)?;
                            let val = self.expr(&p.value)?;
                            let comp = self.b.int(i64::from(computed));
                            let kind = match p.kind {
                                PropertyKind::Init => "init",
                                PropertyKind::Get => "get",
                                PropertyKind::Set => "set",
                            };
                            let kind_ref = self.tag(kind);
                            props.push(self.node("Prop", &[key, val, comp, kind_ref]));
                        }
                        ObjectPropertyKind::SpreadProperty(sp) => {
                            let inner = self.expr(&sp.argument)?;
                            props.push(self.node("SpreadProp", &[inner]));
                        }
                    }
                }
                let props_ref = self.list(props);
                Ok(self.node("Object", &[props_ref]))
            }
            Expression::ArrayExpression(arr) => {
                let mut elems = Vec::with_capacity(arr.elements.len());
                for el in &arr.elements {
                    match el {
                        ArrayExpressionElement::Elision(_) => {
                            elems.push(self.node("Hole", &[]));
                        }
                        ArrayExpressionElement::SpreadElement(sp) => {
                            let inner = self.expr(&sp.argument)?;
                            elems.push(self.node("Spread", &[inner]));
                        }
                        other => match other.as_expression() {
                            Some(ex) => elems.push(self.expr(ex)?),
                            None => return Err("js: unsupported array element".into()),
                        },
                    }
                }
                let elems_ref = self.list(elems);
                Ok(self.node("Array", &[elems_ref]))
            }
            Expression::StaticMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.tag(m.property.name.as_str());
                let comp = self.b.int(0);
                if m.optional {
                    let opt = self.b.int(1);
                    Ok(self.node("Member", &[obj, prop, comp, opt]))
                } else {
                    Ok(self.node("Member", &[obj, prop, comp]))
                }
            }
            Expression::ComputedMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.expr(&m.expression)?;
                let comp = self.b.int(1);
                if m.optional {
                    let opt = self.b.int(1);
                    Ok(self.node("Member", &[obj, prop, comp, opt]))
                } else {
                    Ok(self.node("Member", &[obj, prop, comp]))
                }
            }
            Expression::TemplateLiteral(tl) => {
                let mut parts = Vec::with_capacity(tl.quasis.len() + tl.expressions.len());
                for (i, q) in tl.quasis.iter().enumerate() {
                    let s = q.value.cooked.as_ref().map(|c| c.as_str()).unwrap_or(q.value.raw.as_str());
                    let sr = self.tag(s);
                    parts.push(self.node("Str", &[sr]));
                    if let Some(ex) = tl.expressions.get(i) {
                        parts.push(self.expr(ex)?);
                    }
                }
                let parts_ref = self.list(parts);
                Ok(self.node("Template", &[parts_ref]))
            }
            Expression::TaggedTemplateExpression(tt) => {
                let callee = self.expr(&tt.tag)?;
                let mut cooked = Vec::with_capacity(tt.quasi.quasis.len());
                let mut raw = Vec::with_capacity(tt.quasi.quasis.len());
                for q in &tt.quasi.quasis {
                    match &q.value.cooked {
                        Some(c) => {
                            let sr = self.tag(c.as_str());
                            cooked.push(self.node("Str", &[sr]));
                        }
                        None => {
                            let u = self.tag("undefined");
                            cooked.push(self.node("Ident", &[u]));
                        }
                    }
                    let rr = self.tag(q.value.raw.as_str());
                    raw.push(self.node("Str", &[rr]));
                }
                let cooked_list = self.list(cooked);
                let cooked_arr = self.node("Array", &[cooked_list]);
                let raw_list = self.list(raw);
                let raw_arr = self.node("Array", &[raw_list]);
                let obj_id = self.tag("Object");
                let zero = self.b.int(0);
                let obj_node = self.node("Ident", &[obj_id]);
                let freeze_key = self.tag("freeze");
                let obj_freeze = self.node("Member", &[obj_node, freeze_key, zero]);
                let freeze_raw_args = self.list(vec![raw_arr]);
                let frozen_raw = self.node("Call", &[obj_freeze, freeze_raw_args]);
                let def_prop_key = self.tag("defineProperty");
                let obj_def_prop = self.node("Member", &[obj_node, def_prop_key, zero]);
                let raw_key = self.tag("raw");
                let raw_key_str = self.node("Str", &[raw_key]);
                let val_key = self.tag("value");
                let init_kind = self.tag("init");
                let val_prop = self.node("Prop", &[val_key, frozen_raw, zero, init_kind]);
                let desc_props = self.list(vec![val_prop]);
                let desc_obj = self.node("Object", &[desc_props]);
                let def_prop_args = self.list(vec![cooked_arr, raw_key_str, desc_obj]);
                let with_raw = self.node("Call", &[obj_def_prop, def_prop_args]);
                let freeze_tmpl_args = self.list(vec![with_raw]);
                let tmpl_obj = self.node("Call", &[obj_freeze, freeze_tmpl_args]);
                let mut args = Vec::with_capacity(1 + tt.quasi.expressions.len());
                args.push(tmpl_obj);
                for ex in &tt.quasi.expressions {
                    args.push(self.expr(ex)?);
                }
                let args_ref = self.list(args);
                Ok(self.node("Call", &[callee, args_ref]))
            }
            Expression::SequenceExpression(seq) => {
                let mut exprs = Vec::with_capacity(seq.expressions.len());
                for ex in &seq.expressions {
                    exprs.push(self.expr(ex)?);
                }
                let exprs_ref = self.list(exprs);
                Ok(self.node("Seq", &[exprs_ref]))
            }
            Expression::ChainExpression(ch) => {
                let inner = match &ch.expression {
                    oxc_ast::ast::ChainElement::CallExpression(c) => {
                        let callee = self.expr(&c.callee)?;
                        let mut args = Vec::with_capacity(c.arguments.len());
                        for a in &c.arguments {
                            match a {
                                oxc_ast::ast::Argument::SpreadElement(sp) => {
                                    let inner = self.expr(&sp.argument)?;
                                    args.push(self.node("Spread", &[inner]));
                                }
                                other => match other.as_expression() {
                                    Some(ex) => args.push(self.expr(ex)?),
                                    None => return Err("js: unsupported call argument".into()),
                                },
                            }
                        }
                        let args_ref = self.list(args);
                        if c.optional {
                            let opt = self.b.int(1);
                            self.node("Call", &[callee, args_ref, opt])
                        } else {
                            self.node("Call", &[callee, args_ref])
                        }
                    }
                    oxc_ast::ast::ChainElement::StaticMemberExpression(m) => {
                        let obj = self.expr(&m.object)?;
                        let prop = self.tag(m.property.name.as_str());
                        let zero = self.b.int(0);
                        if m.optional {
                            let opt = self.b.int(1);
                            self.node("Member", &[obj, prop, zero, opt])
                        } else {
                            self.node("Member", &[obj, prop, zero])
                        }
                    }
                    oxc_ast::ast::ChainElement::ComputedMemberExpression(m) => {
                        let obj = self.expr(&m.object)?;
                        let prop = self.expr(&m.expression)?;
                        let one = self.b.int(1);
                        if m.optional {
                            let opt = self.b.int(1);
                            self.node("Member", &[obj, prop, one, opt])
                        } else {
                            self.node("Member", &[obj, prop, one])
                        }
                    }
                    oxc_ast::ast::ChainElement::PrivateFieldExpression(pf) => {
                        let obj = self.expr(&pf.object)?;
                        let key_name = format!("#{}", pf.field.name.as_str());
                        let prop = self.tag(&key_name);
                        let zero = self.b.int(0);
                        if pf.optional {
                            let opt = self.b.int(1);
                            self.node("Member", &[obj, prop, zero, opt])
                        } else {
                            self.node("Member", &[obj, prop, zero])
                        }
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

    fn prop_key(&mut self, key: &PropertyKey<'_>, computed: bool) -> Result<(Ref, bool), String> {
        if computed {
            return match key.as_expression() {
                Some(ex) => Ok((self.expr(ex)?, true)),
                None => Err("js: unsupported computed property key".into()),
            };
        }
        match key {
            PropertyKey::StaticIdentifier(id) => Ok((self.tag(id.name.as_str()), false)),
            PropertyKey::PrivateIdentifier(id) => Ok((self.tag(&format!("#{}", id.name.as_str())), false)),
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
                let comp = self.b.int(0);
                Ok(self.node("Member", &[obj, prop, comp]))
            }
            AssignmentTarget::ComputedMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.expr(&m.expression)?;
                let comp = self.b.int(1);
                Ok(self.node("Member", &[obj, prop, comp]))
            }
            AssignmentTarget::PrivateFieldExpression(pf) => {
                let obj = self.expr(&pf.object)?;
                let key_name = format!("#{}", pf.field.name.as_str());
                let prop = self.tag(&key_name);
                let zero = self.b.int(0);
                Ok(self.node("Member", &[obj, prop, zero]))
            }
            AssignmentTarget::ArrayAssignmentTarget(arr) => {
                let mut elems = Vec::with_capacity(arr.elements.len());
                for el in &arr.elements {
                    match el {
                        Some(mp) => elems.push(self.maybe_default_target(mp)?),
                        None => elems.push(Ref::NIL),
                    }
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
                            let def = match &pi.init {
                                Some(e) => self.expr(e)?,
                                None => Ref::NIL,
                            };
                            let zero = self.b.int(0);
                            props.push(self.node("PropTarget", &[key, val, zero, def]));
                        }
                        AssignmentTargetProperty::AssignmentTargetPropertyProperty(pp) => {
                            let (key, comp) = self.prop_key(&pp.name, pp.computed)?;
                            let val = self.maybe_default_target(&pp.binding)?;
                            let comp_ref = self.b.int(i64::from(comp));
                            props.push(self.node("PropTarget", &[key, val, comp_ref, Ref::NIL]));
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

    fn maybe_default_target(&mut self, t: &oxc_ast::ast::AssignmentTargetMaybeDefault<'_>) -> Result<Ref, String> {
        match t {
            oxc_ast::ast::AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(d) => {
                let left = self.assign_target(&d.binding)?;
                let def = self.expr(&d.init)?;
                Ok(self.node("DefaultTarget", &[left, def]))
            }
            other => match other.as_assignment_target() {
                Some(at) => self.assign_target(at),
                None => Err("js: unsupported default target".into()),
            },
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
                let comp = self.b.int(0);
                Ok(self.node("Member", &[obj, prop, comp]))
            }
            SimpleAssignmentTarget::ComputedMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.expr(&m.expression)?;
                let comp = self.b.int(1);
                Ok(self.node("Member", &[obj, prop, comp]))
            }
            SimpleAssignmentTarget::PrivateFieldExpression(pf) => {
                let obj = self.expr(&pf.object)?;
                let key_name = format!("#{}", pf.field.name.as_str());
                let prop = self.tag(&key_name);
                let zero = self.b.int(0);
                Ok(self.node("Member", &[obj, prop, zero]))
            }
            other => Err(format!("js: unsupported update target {:?}", std::mem::discriminant(other))),
        }
    }
}

// Keep unused imports quiet if oxc refactors Declaration
#[allow(dead_code)]
fn _unused_decl(_: Option<&Declaration<'_>>) {}
