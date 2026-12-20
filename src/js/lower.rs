//! Statement, binding, parameter, and class lowering from OXC AST to QuenchCode `Blocks`.

use oxc_ast::ast::{
    Argument, BindingPattern, CatchParameter, ClassElement, Declaration,
    ExportDefaultDeclarationKind, Expression, ForStatementInit, ForStatementLeft, Function,
    FunctionBody, ImportAttributeKey, ImportDeclarationSpecifier, ImportPhase,
    MethodDefinitionKind, PropertyKey, Statement, StringLiteral,
    VariableDeclaration, VariableDeclarationKind,
};
use oxc_span::Span;

use crate::block::{Blocks, Ref};

/// The key slot of Member and MemberDef distinguishes syntax even when
/// the public string and the private name have identical spelling.
pub(super) enum KeyKind {
    Literal = 0,
    Computed = 1,
    Private = 2,
}

pub(super) struct Lower<'a> {
    pub(super) b: &'a mut Blocks,
    pub(super) src: &'a str,
    pub(super) strict: bool,
    pub(super) surrogate_base: Option<u32>,
}

impl Lower<'_> {
    // A skipped pattern consumes an iterator element. Keep its slot when the
    // specializer materializes the pattern as a table, where nil deletes keys.
    pub(super) const ELISION: Ref = Ref::FALSE;

    pub(super) fn tag(&mut self, s: &str) -> Ref { self.b.string(s.as_bytes()) }
    pub(super) fn flag(&mut self, v: bool) -> Ref { self.b.int(i64::from(v)) }
    pub(super) fn node(&mut self, tag: &str, kids: &[Ref]) -> Ref { super::node(self.b, tag, kids) }
    pub(super) fn list(&mut self, items: Vec<Ref>) -> Ref { self.b.node_of(&items) }
    pub(super) fn opt_tag(&mut self, s: Option<&str>) -> Ref { s.map_or(Ref::NIL, |s| self.tag(s)) }
    pub(super) fn priv_tag(&mut self, name: &str) -> Ref { self.tag(&format!("#{name}")) }

    pub(super) fn opt_expr(&mut self, e: Option<&Expression<'_>>) -> Result<Ref, String> {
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

    pub(super) fn restored_tag(&mut self, s: &str) -> Ref {
        if super::wtf8::has_sentinel(s, self.surrogate_base) {
            let bytes = super::wtf8::restore_surrogates(s.as_bytes(), self.surrogate_base);
            self.b.string(&bytes)
        } else {
            self.tag(s)
        }
    }

    pub(super) fn string_lit_ref(&mut self, s: &StringLiteral<'_>) -> Ref {
        if let Some(raw) = &s.raw {
            if super::wtf8::has_sentinel(raw.as_str(), self.surrogate_base) {
                let bytes = super::wtf8::unescape_js_str(raw.as_str(), true);
                let bytes = super::wtf8::restore_surrogates(&bytes, self.surrogate_base);
                return self.b.string(&bytes);
            }
            if s.value.contains('\u{FFFD}') && raw.contains("\\u") {
                let bytes = super::wtf8::unescape_js_str(raw.as_str(), true);
                return self.b.string(&bytes);
            }
        }
        self.restored_tag(s.value.as_str())
    }

    pub(super) fn directives_use_strict(dirs: &[oxc_ast::ast::Directive<'_>]) -> bool {
        dirs.iter().any(|d| d.directive == "use strict")
    }

    pub(super) fn stmts_with_directives(&mut self, dirs: &[oxc_ast::ast::Directive<'_>], stmts: &[Statement<'_>]) -> Result<Ref, String> {
        let mut out = Vec::with_capacity(dirs.len() + stmts.len());
        let strict = Self::directives_use_strict(dirs);
        for d in dirs {
            let s = self.string_lit_ref(&d.expression);
            let mut lit = self.node("Str", &[s]);
            // An escaped string whose value is "use strict" is not a Use Strict Directive.
            // The interpreter recognizes directives by their lowered string value, so hide
            // such a value from that scan when no real Use Strict Directive follows it.
            if !strict && d.directive != "use strict" && d.expression.value == "use strict" {
                let er = self.list(vec![lit]);
                lit = self.node("Seq", &[er]);
            }
            out.push(self.node("ExprStmt", &[lit]));
        }
        for s in stmts {
            out.push(self.stmt(s)?);
        }
        Ok(self.list(out))
    }

    /// Original source slice for Function.prototype.toString (line terminators preserved).
    pub(super) fn source_ref(&mut self, start: u32, end: u32) -> Ref {
        let bytes = self.src.as_bytes();
        let (start, end) = ((start as usize).min(bytes.len()), (end as usize).min(bytes.len()));
        let slice = if start <= end && self.src.is_char_boundary(start) && self.src.is_char_boundary(end) {
            &bytes[start..end]
        } else {
            &[]
        };
        let bytes = super::wtf8::restore_surrogates(slice, self.surrogate_base);
        self.b.string(&bytes)
    }

    pub(super) fn fn_body(&mut self, body: Option<&FunctionBody<'_>>) -> Result<Ref, String> {
        match body {
            Some(fb) => self.stmts_with_directives(&fb.directives, &fb.statements),
            None => Ok(self.list(Vec::new())),
        }
    }

    pub(super) fn fn_node(&mut self, tag: &str, f: &Function<'_>, keep_name: bool) -> Result<Ref, String> {
        let src = self.source_ref(f.span.start, f.span.end);
        self.fn_node_full(tag, f, keep_name, src, false)
    }

    pub(super) fn fn_node_full(&mut self, tag: &str, f: &Function<'_>, keep_name: bool, src: Ref, is_method: bool) -> Result<Ref, String> {
        let saved_strict = self.strict;
        let fn_strict = saved_strict
            || f.body.as_ref().is_some_and(|fb| Self::directives_use_strict(&fb.directives));
        self.strict = fn_strict;
        let name = if keep_name { self.opt_tag(f.id.as_ref().map(|i| i.name.as_str())) } else { Ref::NIL };
        let params = self.params(&f.params.items, f.params.rest.as_deref())?;
        let body = self.fn_body(f.body.as_deref())?;
        self.strict = saved_strict;
        let is_gen = self.flag(f.generator);
        let is_async = self.flag(f.r#async);
        // Annex B links the hoist and execution passes by declaration.
        // Specialization can reconstruct the same node in different tables.
        if tag == "FuncDecl" {
            let offset = self.b.int(i64::from(f.span.start));
            return Ok(self.node(tag, &[name, params, body, is_gen, is_async, offset, src]));
        }
        let method = self.flag(is_method);
        Ok(self.node(tag, &[name, params, body, is_gen, is_async, src, method]))
    }

    pub(super) fn member(&mut self, obj: Ref, prop: Ref, kind: KeyKind, optional: bool) -> Ref {
        let comp = self.b.int(kind as i64);
        if optional {
            let opt = self.b.int(1);
            self.node("Member", &[obj, prop, comp, opt])
        } else {
            self.node("Member", &[obj, prop, comp])
        }
    }

    pub(super) fn call_args(&mut self, args: &[Argument<'_>], err_msg: &str) -> Result<Ref, String> {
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

    pub(super) fn call_node(&mut self, tag: &str, callee: &Expression<'_>, args: &[Argument<'_>], optional: bool) -> Result<Ref, String> {
        let c = self.expr(callee)?;
        let a = self.call_args(args, if tag == "New" { "js: unsupported new argument" } else { "js: unsupported call argument" })?;
        if optional {
            let opt = self.b.int(1);
            Ok(self.node(tag, &[c, a, opt]))
        } else {
            Ok(self.node(tag, &[c, a]))
        }
    }

    pub(super) fn str_arr(&mut self, items: Vec<Ref>) -> Ref {
        let l = self.list(items);
        self.node("Array", &[l])
    }

    pub(super) fn js_call(&mut self, callee: Ref, args: Vec<Ref>) -> Ref {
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
            | Statement::DebuggerStatement(_) => Ok(self.node("Empty", &[])),
            Statement::ImportDeclaration(imp) => {
                let src = self.tag(imp.source.value.as_str());
                let mut specs = Vec::new();
                if let Some(list) = &imp.specifiers {
                    for sp in list {
                        let (loc, im, is_ns) = match sp {
                            ImportDeclarationSpecifier::ImportSpecifier(s) => {
                                (s.local.name.as_str(), s.imported.name().as_str(), false)
                            }
                            ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => {
                                (s.local.name.as_str(), "default", false)
                            }
                            ImportDeclarationSpecifier::ImportNamespaceSpecifier(s) => {
                                (s.local.name.as_str(), "*", true)
                            }
                        };
                        let lr = self.tag(loc);
                        let ir = self.tag(im);
                        let nf = self.flag(is_ns);
                        specs.push(self.node("ImpSpec", &[lr, ir, nf]));
                    }
                }
                let sp = self.list(specs);
                let defer = self.flag(matches!(imp.phase, Some(ImportPhase::Defer)));
                let source = self.flag(matches!(imp.phase, Some(ImportPhase::Source)));
                let attr_type = imp.with_clause.as_ref().and_then(|wc| {
                    wc.with_entries
                        .iter()
                        .find(|e| match &e.key {
                            ImportAttributeKey::Identifier(id) => id.name == "type",
                            ImportAttributeKey::StringLiteral(s) => s.value == "type",
                        })
                        .map(|e| e.value.value.as_str())
                });
                let attr = self.opt_tag(attr_type);
                Ok(self.node("Import", &[src, sp, defer, attr, source]))
            }
            Statement::ExportAllDeclaration(e) => {
                let src = self.tag(e.source.value.as_str());
                let exp = self.opt_tag(e.exported.as_ref().map(|n| n.name().as_str()));
                Ok(self.node("ExportAll", &[src, exp]))
            }
            Statement::ExportNamedDeclaration(e) => {
                let mut specs = Vec::with_capacity(e.specifiers.len());
                for s in &e.specifiers {
                    let lr = self.tag(s.local.name().as_str());
                    let er = self.tag(s.exported.name().as_str());
                    specs.push(self.node("ExpSpec", &[lr, er]));
                }
                let sp = self.list(specs);
                Ok(self.node("ExportNamed", &[Ref::NIL, Ref::NIL, sp]))
            }
            Statement::ExportFromDeclaration(e) => {
                let src = self.tag(e.source.value.as_str());
                let mut specs = Vec::with_capacity(e.specifiers.len());
                for s in &e.specifiers {
                    let lr = self.tag(s.local.name().as_str());
                    let er = self.tag(s.exported.name().as_str());
                    specs.push(self.node("ExpSpec", &[lr, er]));
                }
                let sp = self.list(specs);
                Ok(self.node("ExportFrom", &[src, sp]))
            }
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
                let cls = self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body, c.span)?;
                Ok(self.node("ClassDecl", &[cls]))
            }
            Statement::WithStatement(w) => {
                let obj = self.expr(&w.object)?;
                let body = self.stmt(&w.body)?;
                Ok(self.node("With", &[obj, body]))
            }
            Statement::ExportDeclaration(e) => {
                let decl = match &e.declaration {
                    Declaration::VariableDeclaration(d) => self.var_decl(d)?,
                    Declaration::FunctionDeclaration(f) => self.fn_node("FuncDecl", f, true)?,
                    Declaration::ClassDeclaration(c) => {
                        let cls = self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body, c.span)?;
                        self.node("ClassDecl", &[cls])
                    }
                    _ => Ref::NIL,
                };
                Ok(self.node("ExportNamed", &[decl, Ref::NIL, Ref::NIL]))
            }
            Statement::ExportDefaultDeclaration(e) => {
                let inner = match &e.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(f) => self.fn_node("FuncDecl", f, true)?,
                    ExportDefaultDeclarationKind::ClassDeclaration(c) => {
                        let cls = self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body, c.span)?;
                        self.node("ClassDecl", &[cls])
                    }
                    other => match other.as_expression() {
                        Some(ex) => {
                            let e = self.expr(ex)?;
                            self.node("ExprStmt", &[e])
                        }
                        None => self.node("Empty", &[]),
                    },
                };
                Ok(self.node("ExportDefault", &[inner]))
            }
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
                        None => Self::ELISION,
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
                    let (key, kind) = self.prop_key(&p.key, p.computed)?;
                    let val = self.binding_pat(&p.value)?;
                    let comp = self.b.int(kind as i64);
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

    pub(super) fn params(&mut self, items: &[oxc_ast::ast::FormalParameter<'_>], rest: Option<&oxc_ast::ast::FormalParameterRest<'_>>) -> Result<Ref, String> {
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

    fn method_source_start(&self, span: Span, is_static: bool) -> u32 {
        if !is_static { return span.start; }
        let b = self.src.as_bytes();
        let mut i = span.start as usize;
        let end = (span.end as usize).min(b.len());
        if b[i..].starts_with(b"static") { i += 6; }
        loop {
            while i < end && matches!(b[i], b' ' | b'\t' | b'\r' | b'\n' | b'\x0b' | b'\x0c') { i += 1; }
            if i + 1 < end && b[i] == b'/' && b[i + 1] == b'/' {
                i += 2;
                while i < end && b[i] != b'\n' && b[i] != b'\r' { i += 1; }
                continue;
            }
            if i + 1 < end && b[i] == b'/' && b[i + 1] == b'*' {
                i += 2;
                while i + 1 < end && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; }
                i = (i + 2).min(end);
                continue;
            }
            break;
        }
        i as u32
    }

    pub(super) fn class_node(&mut self, name: Option<&str>, super_class: Option<&Expression<'_>>, elements: &[ClassElement<'_>], span: Span) -> Result<Ref, String> {
        let saved_strict = self.strict;
        self.strict = true;
        let name_ref = self.opt_tag(name);
        let super_ref = self.opt_expr(super_class)?;
        let mut ctor = Ref::NIL;
        let mut members = Vec::new();
        let mut backing_slots = Vec::new();
        for el in elements {
            match el {
                ClassElement::MethodDefinition(m) => {
                    let (key, key_kind) = self.prop_key(&m.key, m.computed)?;
                    let src_start = self.method_source_start(m.span, m.r#static);
                    let src = self.source_ref(src_start, m.span.end);
                    let fn_node = self.fn_node_full("FuncExpr", &m.value, false, src, true)?;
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
                    let cp = self.b.int(key_kind as i64);
                    members.push(self.node("MemberDef", &[kr, key, fn_node, st, cp]));
                }
                ClassElement::PropertyDefinition(p) => {
                    let (key, kind) = self.prop_key(&p.key, p.computed)?;
                    let val = self.opt_expr(p.value.as_ref())?;
                    let kr = self.tag("field");
                    let st = self.flag(p.r#static);
                    let cp = self.b.int(kind as i64);
                    members.push(self.node("MemberDef", &[kr, key, val, st, cp]));
                }
                ClassElement::StaticBlock(sb) => {
                    let body = self.stmts(&sb.body)?;
                    let kr = self.tag("static-block");
                    let one = self.b.int(1);
                    let zero = self.b.int(0);
                    members.push(self.node("MemberDef", &[kr, Ref::NIL, body, one, zero]));
                }
                ClassElement::AccessorProperty(ap) => {
                    let (key, kind) = self.prop_key(&ap.key, ap.computed)?;
                    let val = self.opt_expr(ap.value.as_ref())?;
                    // Backing storage has no source identifier, even for direct eval.
                    let slot = self.tag(&format!("%accessor:{}", members.len()));
                    backing_slots.push(slot);
                    let st = self.flag(ap.r#static);
                    let cp = self.b.int(kind as i64);
                    let z = self.b.int(0);
                    let fkr = self.tag("field");
                    let private = self.b.int(KeyKind::Private as i64);
                    members.push(self.node("MemberDef", &[fkr, slot, val, st, private]));
                    let this_r = self.node("This", &[]);
                    let get_mem = self.member(this_r, slot, KeyKind::Private, false);
                    let ret_stmt = self.node("Return", &[get_mem]);
                    let get_body = self.list(vec![ret_stmt]);
                    let empty_p = self.list(Vec::new());
                    let get_fn = self.node("FuncExpr", &[Ref::NIL, empty_p, get_body, z, z]);
                    let gkr = self.tag("get");
                    members.push(self.node("MemberDef", &[gkr, key, get_fn, st, cp]));
                    let pn = self.tag("value");
                    let set_p = self.list(vec![pn]);
                    let this_s = self.node("This", &[]);
                    let set_mem = self.member(this_s, slot, KeyKind::Private, false);
                    let eq = self.tag("=");
                    let val_id = self.node("Ident", &[pn]);
                    let assign = self.node("Assign", &[eq, set_mem, val_id]);
                    let expr_s = self.node("ExprStmt", &[assign]);
                    let set_body = self.list(vec![expr_s]);
                    let set_fn = self.node("FuncExpr", &[Ref::NIL, set_p, set_body, z, z]);
                    let skr = self.tag("set");
                    members.push(self.node("MemberDef", &[skr, key, set_fn, st, cp]));
                }
                other => return Err(format!("js: unsupported class element {:?}", std::mem::discriminant(other))),
            }
        }
        let mr = self.list(members);
        // The class's private names ("#x" tags, each once, in order): the static scope of its private members.
        let mut privs: Vec<&str> = Vec::new();
        for el in elements {
            let key = match el {
                ClassElement::MethodDefinition(m) => Some(&m.key),
                ClassElement::PropertyDefinition(p) => Some(&p.key),
                ClassElement::AccessorProperty(a) => Some(&a.key),
                _ => None,
            };
            if let Some(PropertyKey::PrivateIdentifier(id)) = key {
                if !privs.contains(&id.name.as_str()) {
                    privs.push(id.name.as_str());
                }
            }
        }
        let mut priv_tags: Vec<Ref> = privs.iter().map(|n| self.priv_tag(n)).collect();
        priv_tags.extend(backing_slots);
        let pr = self.list(priv_tags);
        let src = self.source_ref(span.start, span.end);
        self.strict = saved_strict;
        Ok(self.node("Class", &[name_ref, super_ref, ctor, mr, pr, src]))
    }

}
