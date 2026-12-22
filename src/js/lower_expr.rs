//! Expression, template, property-key, and assignment-target lowering for `Lower`.

use oxc_ast::ast::{
    ArrayExpressionElement, ArrowFunctionBody, AssignmentOperator, AssignmentTarget,
    AssignmentTargetMaybeDefault, AssignmentTargetProperty, BinaryOperator, ChainElement,
    Expression, ImportPhase, LogicalOperator, ObjectPropertyKind, PropertyKey, PropertyKind,
    SimpleAssignmentTarget, UnaryOperator, UpdateOperator,
};
use oxc_span::GetSpan;

use crate::block::Ref;

use super::lower::{KeyKind, Lower};

fn binary_op(op: BinaryOperator) -> &'static str {
    match op {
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
    }
}

impl Lower<'_> {
    /// Bound traversal depth for every syntax walker. Only the list of
    /// steps is split. The interpreter threads the accumulator left to right.
    fn binary_steps(&mut self, steps: &[Ref]) -> Ref {
        if steps.len() == 1 {
            return steps[0];
        }
        let (a, b) = steps.split_at(steps.len() / 2);
        let left = self.binary_steps(a);
        let right = self.binary_steps(b);
        self.node("BinSteps", &[left, right])
    }

    pub(super) fn expr(&mut self, e: &Expression<'_>) -> Result<Ref, String> {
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
                let r = self.string_lit_ref(s);
                Ok(self.node("Str", &[r]))
            }
            Expression::BooleanLiteral(bl) => {
                let r = self.flag(bl.value);
                Ok(self.node("Bool", &[r]))
            }
            Expression::NullLiteral(_) => Ok(self.node("Null", &[])),
            Expression::RegExpLiteral(re) => {
                let pat = self.restored_tag(re.regex.pattern.text.as_str());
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
                Ok(self.member(obj, prop, KeyKind::Private, pf.optional))
            }
            Expression::PrivateInExpression(pi) => {
                let prop = self.priv_tag(pi.left.name.as_str());
                let key = self.node("PrivStr", &[prop]);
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
                let opts = self.opt_expr(im.options.as_ref())?;
                let defer = self.flag(matches!(im.phase, Some(ImportPhase::Defer)));
                let source = self.flag(matches!(im.phase, Some(ImportPhase::Source)));
                Ok(self.node("ImportExpr", &[src_e, opts, defer, source]))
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
                // Keep the first operation intact. The rest form an ordered
                // sequence of updates to its value, never reassociated operands.
                let mut first = &**bin;
                let mut rest = Vec::new();
                while let Expression::BinaryExpression(left) = &first.left {
                    rest.push((first.operator, &first.right));
                    first = left;
                }
                let op = self.tag(binary_op(first.operator));
                let lhs = self.expr(&first.left)?;
                let rhs = self.expr(&first.right)?;
                let seed = self.node("Binary", &[op, lhs, rhs]);
                if rest.is_empty() {
                    return Ok(seed);
                }
                let mut steps = Vec::with_capacity(rest.len());
                for (operator, arg) in rest.into_iter().rev() {
                    let op = self.tag(binary_op(operator));
                    let rhs = self.expr(arg)?;
                    steps.push(self.node("BinStep", &[op, rhs]));
                }
                let steps = self.binary_steps(&steps);
                Ok(self.node("BinaryChain", &[seed, steps]))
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
                let lstart = a.left.span().start as usize;
                let b = self.src.as_bytes();
                let mut k = lstart.min(b.len());
                loop {
                    while k > 0 && matches!(b[k - 1], b' ' | b'\t' | b'\r' | b'\n' | b'\x0b' | b'\x0c') { k -= 1; }
                    if k >= 2 && b[k - 2] == b'*' && b[k - 1] == b'/' {
                        let mut j = k - 2;
                        while j >= 2 && !(b[j - 2] == b'/' && b[j - 1] == b'*') { j -= 1; }
                        k = if j >= 2 { j - 2 } else { 0 };
                        continue;
                    }
                    break;
                }
                let paren = (a.span.start as usize) < lstart || (k > 0 && b[k - 1] == b'(');
                let target = self.assign_target_paren(&a.left, paren, false)?;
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
                let saved_strict = self.strict;
                let child_strict = saved_strict || match &a.body {
                    ArrowFunctionBody::FunctionBody(fb) => Self::directives_use_strict(&fb.directives),
                    _ => false,
                };
                self.strict = child_strict;
                let params = self.params(&a.params.items, a.params.rest.as_deref())?;
                let (body, eb) = match &a.body {
                    ArrowFunctionBody::FunctionBody(fb) => (self.stmts_with_directives(&fb.directives, &fb.statements)?, false),
                    other => (self.expr(other.as_expression().ok_or("js: unsupported arrow body")?)?, true),
                };
                self.strict = saved_strict;
                let eb = self.flag(eb);
                let is_async = self.flag(a.r#async);
                let src = self.source_ref(a.span.start, a.span.end);
                Ok(self.node("Arrow", &[params, body, eb, is_async, src]))
            }
            Expression::ClassExpression(c) => self.class_node(c.id.as_ref().map(|i| i.name.as_str()), c.heritage.as_ref().map(|h| &h.expression), &c.body.body, c.span),
            Expression::ObjectExpression(obj) => {
                let mut props = Vec::with_capacity(obj.properties.len());
                for pk in &obj.properties {
                    match pk {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            let (key, key_kind) = self.prop_key(&p.key, p.computed)?;
                            let is_method_syntax = p.method || !matches!(p.kind, PropertyKind::Init);
                            let val = match &p.value {
                                Expression::FunctionExpression(f) if is_method_syntax => {
                                    let src = self.source_ref(p.span.start, p.span.end);
                                    self.fn_node_full("FuncExpr", f, true, src, true)?
                                }
                                _ => self.expr(&p.value)?,
                            };
                            let comp = self.b.int(key_kind as i64);
                            let kind = self.tag(match p.kind {
                                PropertyKind::Init if p.method => "method",
                                PropertyKind::Init if p.shorthand => "shorthand",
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
                Ok(self.member(obj, prop, KeyKind::Literal, m.optional))
            }
            Expression::ComputedMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.expr(&m.expression)?;
                Ok(self.member(obj, prop, KeyKind::Computed, m.optional))
            }
            Expression::TemplateLiteral(tl) => {
                let mut parts = Vec::with_capacity(tl.quasis.len() + tl.expressions.len());
                for (i, q) in tl.quasis.iter().enumerate() {
                    let sr = if super::wtf8::has_sentinel(q.value.raw.as_str(), self.surrogate_base) {
                        let bytes = super::wtf8::unescape_js_str(q.value.raw.as_str(), false);
                        let bytes = super::wtf8::restore_surrogates(&bytes, self.surrogate_base);
                        self.b.string(&bytes)
                    } else if let Some(c) = q.value.cooked.as_ref()
                        && c.contains('\u{FFFD}')
                        && q.value.raw.contains("\\u")
                    {
                        let bytes = super::wtf8::unescape_js_str(q.value.raw.as_str(), false);
                        self.b.string(&bytes)
                    } else {
                        self.tag(q.value.cooked.as_ref().map(|c| c.as_str()).unwrap_or(q.value.raw.as_str()))
                    };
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
                        self.member(obj, prop, KeyKind::Literal, m.optional)
                    }
                    ChainElement::ComputedMemberExpression(m) => {
                        let obj = self.expr(&m.object)?;
                        let prop = self.expr(&m.expression)?;
                        self.member(obj, prop, KeyKind::Computed, m.optional)
                    }
                    ChainElement::PrivateFieldExpression(pf) => {
                        let obj = self.expr(&pf.object)?;
                        let prop = self.priv_tag(pf.field.name.as_str());
                        self.member(obj, prop, KeyKind::Private, pf.optional)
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
                    let v = if super::wtf8::has_sentinel(q.value.raw.as_str(), self.surrogate_base) {
                        let bytes = super::wtf8::unescape_js_str(q.value.raw.as_str(), false);
                        let bytes = super::wtf8::restore_surrogates(&bytes, self.surrogate_base);
                        self.b.string(&bytes)
                    } else {
                        self.tag(c.as_str())
                    };
                    self.node("Str", &[v])
                }
                None => {
                    let u = self.tag("undefined");
                    self.node("Ident", &[u])
                }
            });
            let r = self.restored_tag(q.value.raw.as_str());
            raw.push(self.node("Str", &[r]));
        }
        let cooked_arr = self.str_arr(cooked);
        let raw_arr = self.str_arr(raw);
        // The specializer rebuilds AST nodes as tables, so cache template objects by a
        // parse-unique site index stored in the node rather than by node identity.
        let site_id = self.b.int(i64::from(self.b.nodes()));
        let tmpl_obj = self.node("TagTmpl", &[cooked_arr, raw_arr, site_id]);
        let mut args = Vec::with_capacity(1 + tt.quasi.expressions.len());
        args.push(tmpl_obj);
        for ex in &tt.quasi.expressions {
            args.push(self.expr(ex)?);
        }
        Ok(self.js_call(callee, args))
    }

    pub(super) fn prop_key(&mut self, key: &PropertyKey<'_>, computed: bool) -> Result<(Ref, KeyKind), String> {
        if computed {
            return Ok((self.expr(key.as_expression().ok_or("js: unsupported computed property key")?)?, KeyKind::Computed));
        }
        match key {
            PropertyKey::StaticIdentifier(id) => Ok((self.tag(id.name.as_str()), KeyKind::Literal)),
            PropertyKey::PrivateIdentifier(id) => Ok((self.priv_tag(id.name.as_str()), KeyKind::Private)),
            PropertyKey::StringLiteral(s) => {
                let r = self.string_lit_ref(s);
                Ok((r, KeyKind::Literal))
            }
            PropertyKey::NumericLiteral(n) => Ok((self.tag(&format_js_num(n.value)), KeyKind::Literal)),
            PropertyKey::BigIntLiteral(bi) => Ok((self.tag(bi.value.as_str().trim_end_matches('n')), KeyKind::Literal)),
            other => Err(format!("js: unsupported property key {:?}", std::mem::discriminant(other))),
        }
    }

    pub(super) fn assign_target(&mut self, t: &AssignmentTarget<'_>) -> Result<Ref, String> {
        self.assign_target_paren(t, false, false)
    }

    fn pattern_target(&mut self, t: &AssignmentTarget<'_>) -> Result<Ref, String> {
        self.assign_target_paren(t, false, true)
    }

    fn assign_target_paren(&mut self, t: &AssignmentTarget<'_>, parenthesized: bool, in_pattern: bool) -> Result<Ref, String> {
        match t {
            AssignmentTarget::AssignmentTargetIdentifier(id) => {
                let r = self.tag(id.name.as_str());
                let p = self.flag(parenthesized);
                Ok(self.node("Ident", &[r, p]))
            }
            AssignmentTarget::StaticMemberExpression(m) => {
                let obj = self.expr(&m.object)?;
                let prop = self.tag(m.property.name.as_str());
                Ok(self.member(obj, prop, KeyKind::Literal, false))
            }
            AssignmentTarget::ComputedMemberExpression(m) => {
                if let Expression::Identifier(id) = &m.object
                    && id.name == "__qc_webcompat_lhs__"
                {
                    if self.strict || in_pattern { return Err("Cannot assign to this expression".into()); }
                    let inner = self.expr(&m.expression)?;
                    return Ok(self.node("WebCompatCallTarget", &[inner]));
                }
                let obj = self.expr(&m.object)?;
                let prop = self.expr(&m.expression)?;
                Ok(self.member(obj, prop, KeyKind::Computed, false))
            }
            AssignmentTarget::PrivateFieldExpression(pf) => {
                let obj = self.expr(&pf.object)?;
                let prop = self.priv_tag(pf.field.name.as_str());
                Ok(self.member(obj, prop, KeyKind::Private, false))
            }
            AssignmentTarget::ArrayAssignmentTarget(arr) => {
                let mut elems = Vec::with_capacity(arr.elements.len());
                for el in &arr.elements {
                    elems.push(match el {
                        Some(mp) => self.maybe_default_target(mp)?,
                        None => Self::ELISION,
                    });
                }
                let rest = match &arr.rest {
                    Some(r) => self.pattern_target(&r.target)?,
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
                            let cr = self.b.int(comp as i64);
                            props.push(self.node("PropTarget", &[key, val, cr, Ref::NIL]));
                        }
                    }
                }
                let rest = match &obj.rest {
                    Some(r) => self.pattern_target(&r.target)?,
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
                let left = self.pattern_target(&d.binding)?;
                let def = self.expr(&d.init)?;
                Ok(self.node("DefaultTarget", &[left, def]))
            }
            other => self.pattern_target(other.as_assignment_target().ok_or("js: unsupported default target")?),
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
                Ok(self.member(obj, prop, KeyKind::Literal, false))
            }
            SimpleAssignmentTarget::ComputedMemberExpression(m) => {
                if let Expression::Identifier(id) = &m.object
                    && id.name == "__qc_webcompat_lhs__"
                {
                    if self.strict { return Err("Cannot assign to this expression".into()); }
                    let inner = self.expr(&m.expression)?;
                    return Ok(self.node("WebCompatCallTarget", &[inner]));
                }
                let obj = self.expr(&m.object)?;
                let prop = self.expr(&m.expression)?;
                Ok(self.member(obj, prop, KeyKind::Computed, false))
            }
            SimpleAssignmentTarget::PrivateFieldExpression(pf) => {
                let obj = self.expr(&pf.object)?;
                let prop = self.priv_tag(pf.field.name.as_str());
                Ok(self.member(obj, prop, KeyKind::Private, false))
            }
            other => Err(format!("js: unsupported update target {:?}", std::mem::discriminant(other))),
        }
    }
}

/// A number as JS's Number::toString prints it (a numeric property key's name).
fn format_js_num(f: f64) -> String {
    if f.is_nan() { "NaN".into() }
    else if f.is_infinite() { if f.is_sign_positive() { "Infinity" } else { "-Infinity" }.into() }
    else if f == 0.0 { "0".into() }
    else { dragonbox_ecma::Buffer::new().format(f).into() }
}
