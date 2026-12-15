use super::*;
use crate::bytecode::{CALL_INVOKE, JUMP_IF_FALSE, REGISTER_MOVE};

mod constructors;
mod elements;

/// What a class's elements are lowered against: its scopes, home bindings and whether it
/// extends a heritage (`derived`).
struct ClassCtx<'s, 'c, 'a> {
    class: &'c Class<'a>,
    scopes: &'s capture_scope::ScopeChain,
    method_home_atoms: &'s MethodHomeAtoms,
    homes: ClassHomes,
    derived: bool,
}

/// The hidden bindings a class's code reaches its own home object and constructor through.
#[derive(Clone, Copy)]
struct ClassHomes {
    class: Atom,
    constructor: Atom,
}

/// The bindings and heritage a class's scope opens with (`open_class`).
struct ClassOpen {
    first_slot: usize,
    clone_plan: Option<usize>,
    class_binding: Option<Atom>,
    heritage: Option<Register>,
    super_atom: Option<Atom>,
}

/// The home binding of each method of a class, by the method's start, sorted by start.
#[derive(Default)]
struct MethodHomeAtoms(Vec<(u32, Atom)>);

impl std::ops::Index<&u32> for MethodHomeAtoms {
    type Output = Atom;

    fn index(&self, start: &u32) -> &Atom {
        let index = self
            .0
            .binary_search_by_key(start, |(method, _)| *method)
            .expect("a method with a home binding");
        &self.0[index].1
    }
}

/// A class's members: the home atoms of its methods and its fields and constructor.
struct ClassMembers<'c, 'a> {
    method_home_atoms: MethodHomeAtoms,
    fields: Vec<ClassField<'c>>,
    instance_fields: Vec<ClassField<'c>>,
    instance_private_methods: Vec<Atom>,
    constructor: Option<(&'c MethodDefinition<'a>, Span)>,
}

impl FunctionCompiler<'_, '_> {
    pub(super) fn lower_class(
        &mut self,
        class: &Class<'_>,
        bind_name: bool,
        inferred_name: Option<&str>,
    ) -> Register {
        let open = self.open_class(class);
        let members = self.class_members(class);
        let homes = self.class_homes(class, &members);
        let has_private_bindings = self.push_private_names(class, homes);
        self.declare_field_initializer_names(&members.fields);
        self.fill_class_clone(open.clone_plan, open.first_slot);
        let scopes = self.capture_scopes();
        let ctx = ClassCtx {
            class,
            scopes: &scopes,
            method_home_atoms: &members.method_home_atoms,
            homes,
            derived: open.heritage.is_some(),
        };
        self.compile_field_initializers(&members.fields, &ctx);
        let constructor_id = self.compile_constructors(&members, &ctx);
        let class_value = self.create_class_value(constructor_id, open.super_atom, homes.class);
        self.name_class(class, class_value, inferred_name);
        let prototype = self.define_prototype(class_value, homes.constructor);
        self.mark_static_private_names(class, class_value);
        if let Some(base) = open.heritage {
            self.link_heritage(base, prototype, class_value);
        }
        self.define_class_elements(&ctx, class_value, prototype);
        if let Some(binding) = open.class_binding {
            self.initialize_class_binding(binding, class_value);
        }
        self.define_static_elements(&ctx, class_value);
        self.leave_class_scopes(&open, has_private_bindings);
        if bind_name {
            self.bind_class_declaration_name(class, class_value);
        }
        class_value
    }

    /// Opens a class's scopes: its clone plan, its own name's binding, its heritage and the
    /// super binding, and reserves the hidden names of its computed keys and accessors.
    fn open_class(&mut self, class: &Class<'_>) -> ClassOpen {
        // Emit before heritage/TDZ evaluation, then fill from the class's allocated
        // locals. This preserves earlier class evaluations before their slots change.
        let first_slot = self.locals.len();
        let clone_plan = self.open_class_clone();
        let class_binding = self.declare_class_binding(class);
        let heritage = self.lower_heritage(class);
        let super_atom = self.declare_super_binding(class, heritage.is_some());
        self.reserve_element_names(class);
        ClassOpen {
            first_slot,
            clone_plan,
            class_binding,
            heritage,
            super_atom,
        }
    }

    fn class_members<'c, 'a>(&mut self, class: &'c Class<'a>) -> ClassMembers<'c, 'a> {
        let method_home_atoms = self.declare_method_homes(class);
        let fields = self.class_fields(class);
        let instance_fields = fields
            .iter()
            .copied()
            .filter(|field| !class_field_static(*field))
            .collect();
        let instance_private_methods = self.instance_private_methods(class);
        ClassMembers {
            method_home_atoms,
            fields,
            instance_fields,
            instance_private_methods,
            constructor: class_constructor(class),
        }
    }

    /// The hidden home bindings of a class and its constructor.
    fn class_homes(&mut self, class: &Class<'_>, members: &ClassMembers<'_, '_>) -> ClassHomes {
        let constructor = match members.constructor {
            Some((method, _)) => members.method_home_atoms[&method.span.start],
            None => self.hidden_local(&format!(
                "{}implicit-constructor:{}",
                crate::bytecode::HOME_BINDING_PREFIX,
                class.span.start
            )),
        };
        let class_home = self.hidden_local(&format!(
            "{}class:{}",
            crate::bytecode::HOME_BINDING_PREFIX,
            class.span.start
        ));
        ClassHomes {
            class: class_home,
            constructor,
        }
    }

    /// Brings the class's private names into scope, returning whether it has any.
    fn push_private_names(&mut self, class: &Class<'_>, homes: ClassHomes) -> bool {
        let private_bindings = self.class_private_bindings(class, (homes.class, homes.constructor));
        let has_private_bindings = !private_bindings.is_empty();
        if has_private_bindings {
            self.push_private_bindings(private_bindings);
        }
        has_private_bindings
    }

    /// The class value, a closure of the constructor, bound to its super and home names.
    fn create_class_value(
        &mut self,
        constructor_id: u32,
        super_atom: Option<Atom>,
        class_home_atom: Atom,
    ) -> Register {
        let class_value = self.reg();
        self.emit(
            CLOSURE_MAKER,
            class_value,
            Register::from_raw(0),
            Register::from_raw(0),
            constructor_id,
        );
        if let Some(super_atom) = super_atom {
            self.store_atom(super_atom, class_value);
        }
        self.store_atom(class_home_atom, class_value);
        class_value
    }

    fn define_class_elements(
        &mut self,
        ctx: &ClassCtx<'_, '_, '_>,
        class_value: Register,
        prototype: Register,
    ) {
        for element in &ctx.class.body.body {
            self.stage_computed_key(element);
        }
        for element in &ctx.class.body.body {
            self.define_element(element, ctx, class_value, prototype);
        }
    }

    /// Pops the lexical scopes a class opened for its private names, super and its own name.
    fn leave_class_scopes(&mut self, open: &ClassOpen, private: bool) {
        for _ in [
            private,
            open.super_atom.is_some(),
            open.class_binding.is_some(),
        ]
        .into_iter()
        .filter(|open| *open)
        {
            self.pop_lexical_scope();
        }
    }
    /// Initializes a class declaration's binding from its class value, rejecting a nameless one.
    fn bind_class_declaration_name(&mut self, class: &Class<'_>, class_value: Register) {
        let Some(name) = &class.id else {
            self.owner
                .reject(class.span, "class declaration requires a name");
            return;
        };
        let atom = self.owner.atom(name.name.as_str());
        self.initialize_atom(atom, class_value);
    }

    fn declare_class_binding(&mut self, class: &Class<'_>) -> Option<Atom> {
        class.id.as_ref().map(|identifier| {
            let source = self.owner.atom(identifier.name.as_str());
            let binding = self.hidden_local(&format!(
                "{}\0quench:class-binding:{}",
                identifier.name.as_str(),
                self.function_id
            ));
            let slot = self.regs.local_slots[&binding];
            self.emit(
                TDZ_INIT,
                Register::from_raw(0),
                Register::from_raw(0),
                Register::from_raw(0),
                u32::from(slot),
            );
            self.push_lexical_binding(source, binding, LexicalBindingKind::Immutable);
            binding
        })
    }

    /// Evaluates a class's heritage in strict code and checks it.
    fn lower_heritage(&mut self, class: &Class<'_>) -> Option<Register> {
        let heritage = class.heritage.as_ref().map(|heritage| {
            let outer_strict = std::mem::replace(&mut self.strict, true);
            let value = self.expression(&heritage.expression);
            self.strict = outer_strict;
            value
        });
        if let Some(heritage) = heritage {
            self.emit(
                CLASS_HERITAGE_CHECK,
                heritage,
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
        }
        heritage
    }

    fn declare_super_binding(&mut self, class: &Class<'_>, derived: bool) -> Option<Atom> {
        derived.then(|| {
            let atom = self.hidden_local(&format!("\0quench:class-super:{}", class.span.start));
            let super_binding = self.owner.atom("\0quench:super");
            self.push_lexical_binding(super_binding, atom, LexicalBindingKind::Mutable);
            atom
        })
    }

    /// Reserves the hidden names of computed keys and the names of auto accessors.
    fn reserve_element_names(&mut self, class: &Class<'_>) {
        for element in &class.body.body {
            if let Some((_, span)) = computed_element(element) {
                self.hidden_local(&computed_field_key_name(span.start));
            }
            if let ClassElement::AccessorProperty(accessor) = element {
                self.owner.reserve_auto_accessor_name(accessor.span);
                if !accessor.decorators.is_empty() {
                    self.owner
                        .reject(accessor.span, "decorated class accessors are unsupported");
                }
            }
        }
    }

    fn declare_method_homes(&mut self, class: &Class<'_>) -> MethodHomeAtoms {
        let mut method_home_atoms = Vec::new();
        for element in &class.body.body {
            if let ClassElement::MethodDefinition(method) = element {
                let atom = self.hidden_local(&format!(
                    "{}{}",
                    crate::bytecode::HOME_BINDING_PREFIX,
                    method.span.start
                ));
                method_home_atoms.push((method.span.start, atom));
            }
        }
        method_home_atoms.sort_unstable_by_key(|(method, _)| *method);
        MethodHomeAtoms(method_home_atoms)
    }

    /// The fields and auto accessors of a class body, in element order.
    fn class_fields<'c>(&mut self, class: &'c Class<'c>) -> Vec<ClassField<'c>> {
        class
            .body
            .body
            .iter()
            .filter_map(|element| match element {
                ClassElement::PropertyDefinition(field) => {
                    Some(ClassField::Property(field.as_ref()))
                }
                ClassElement::AccessorProperty(accessor) => {
                    let backing = self.owner.private_name_atom(accessor.span);
                    Some(ClassField::AutoAccessor { accessor, backing })
                }
                _ => None,
            })
            .collect()
    }

    fn declare_field_initializer_names(&mut self, fields: &[ClassField<'_>]) {
        for field in fields {
            if class_field_initializer(*field).is_some() {
                self.hidden_local(&class_field_initializer_name(
                    class_field_span(*field).start,
                ));
            }
        }
    }

    fn name_class(
        &mut self,
        class: &Class<'_>,
        class_value: Register,
        inferred_name: Option<&str>,
    ) {
        if let Some(name) = class
            .id
            .as_ref()
            .map(|identifier| identifier.name.as_str())
            .or(inferred_name)
        {
            let atom = self.owner.atom(name);
            self.emit_function_name(class_value, atom);
        }
    }

    /// Reads the class's `prototype` and defines its `constructor`, returning the prototype.
    fn define_prototype(&mut self, class_value: Register, constructor_home_atom: Atom) -> Register {
        let prototype = self.reg();
        let prototype_atom = self.owner.atom("prototype");
        let prototype_cache = self.owner.cache_site();
        self.emit(
            FIELD_READ,
            prototype,
            Register::from_raw(FieldBase::register(class_value).0),
            Register::from_raw(prototype_cache),
            prototype_atom.raw(),
        );
        self.define_class_method(prototype, class_value, None, Some("constructor"));
        self.store_atom(constructor_home_atom, prototype);
        prototype
    }

    /// Marks the static private names the class defines before its static fields execute.
    fn mark_static_private_names(&mut self, class: &Class<'_>, class_value: Register) {
        // Static methods/accessors exist before static fields execute. Data
        // fields acquire their brand only when their initializer completes;
        // instance members never brand the prototype merely by being declared.
        let mut initialized_static_names = FxHashSet::default();
        for element in &class.body.body {
            let Some((name, accessor_name)) = static_private_spans(element) else {
                continue;
            };
            for name in name.into_iter().chain(accessor_name) {
                let atom = self.owner.private_name_atom(name);
                if self.owner.private_name_is_overridden(atom)
                    || !initialized_static_names.insert(atom)
                {
                    continue;
                }
                self.emit(
                    PRIVATE_NAME_MARK,
                    Register::from_raw(0),
                    class_value,
                    class_value,
                    atom.raw(),
                );
            }
        }
    }

    /// Links a class to its heritage: the prototype chain and the constructor's parent.
    fn link_heritage(&mut self, base: Register, prototype: Register, class_value: Register) {
        let base_prototype = self.reg();
        let null = self.literal(Constant::Null);
        let is_null = self.emit_binary(
            BinaryOperator::StrictEquality as u32,
            Operand::register(base),
            Operand::register(null),
        );
        let get_constructor_prototype = self.emit(
            JUMP_IF_FALSE,
            is_null,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.emit(
            REGISTER_MOVE,
            base_prototype,
            null,
            Register::from_raw(0),
            0,
        );
        let skip_constructor_prototype = self.emit(
            JUMP,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(get_constructor_prototype);
        let prototype_atom = self.owner.atom("prototype");
        let prototype_cache = self.owner.cache_site();
        self.emit(
            FIELD_READ,
            base_prototype,
            Register::from_raw(FieldBase::register(base).0),
            Register::from_raw(prototype_cache),
            prototype_atom.raw(),
        );
        self.patch(skip_constructor_prototype);
        self.set_prototype(prototype, base_prototype);
        let set_constructor_parent = self.emit(
            JUMP_IF_FALSE,
            is_null,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let skip_constructor_parent = self.emit(
            JUMP,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(set_constructor_parent);
        self.set_prototype(class_value, base);
        self.patch(skip_constructor_parent);
    }

    /// Evaluates a computed element's key once, under strict code, into its hidden name.
    fn stage_computed_key(&mut self, element: &ClassElement<'_>) {
        let Some((key, span)) = computed_element(element) else {
            return;
        };
        let Some(key) = key else {
            self.owner
                .reject(span, "computed class element key is unsupported");
            return;
        };
        let outer_strict = std::mem::replace(&mut self.strict, true);
        let raw_key = self.expression(key);
        self.strict = outer_strict;
        let key_value = self.reg();
        self.emit(
            PROPERTY_KEY_CONVERT,
            key_value,
            raw_key,
            Register::from_raw(0),
            0,
        );
        let key_atom = self.owner.atom(&computed_field_key_name(span.start));
        self.store_atom(key_atom, key_value);
    }
}

/// The class's constructor method and the span of the class it belongs to.
fn class_constructor<'c, 'a>(class: &'c Class<'a>) -> Option<(&'c MethodDefinition<'a>, Span)> {
    class.body.body.iter().find_map(|element| match element {
        ClassElement::MethodDefinition(method)
            if method.kind == MethodDefinitionKind::Constructor =>
        {
            Some((method.as_ref(), class.span))
        }
        _ => None,
    })
}

/// A computed element's key expression (none for a non-expression key) and span, or `None`
/// for an element without a computed key.
fn computed_element<'c, 'a>(
    element: &'c ClassElement<'a>,
) -> Option<(Option<&'c Expression<'a>>, Span)> {
    match element {
        ClassElement::PropertyDefinition(field) if field.computed => {
            Some((field.key.as_expression(), field.span))
        }
        ClassElement::MethodDefinition(method) if method.computed => {
            Some((method.key.as_expression(), method.span))
        }
        ClassElement::AccessorProperty(accessor) if accessor.computed => {
            Some((accessor.key.as_expression(), accessor.span))
        }
        _ => None,
    }
}

/// The spans of a static method's or accessor's private names: the element's own span for an
/// accessor, and its key for a private key.
fn static_private_spans(element: &ClassElement<'_>) -> Option<(Option<Span>, Option<Span>)> {
    match element {
        ClassElement::MethodDefinition(method) if method.r#static => Some((
            matches!(&method.key, PropertyKey::PrivateIdentifier(_)).then(|| method.key.span()),
            None,
        )),
        ClassElement::AccessorProperty(accessor) if accessor.r#static => Some((
            Some(accessor.span),
            matches!(&accessor.key, PropertyKey::PrivateIdentifier(_)).then(|| accessor.key.span()),
        )),
        _ => None,
    }
}
