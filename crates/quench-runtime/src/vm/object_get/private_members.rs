//! Vm object get: private members.

use super::*;
use crate::vm::private_slots::refusals::PrivateRefusal;
use crate::vm::private_slots::refusals::PrivateAccess;

mod home_chain;

impl Vm {
    /// The value of private field `atom` of `target` under the running frame's home for the
    /// name. A target without the field, or whose element is a method or accessor, answers
    /// `None`, leaving the access to the general path, which throws or calls it.
    pub fn private_field_value(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        atom: Atom,
    ) -> Option<Value> {
        let home = self.private_name_home(p, atom)?;
        self.private_field(target, PrivateBrand { home, name: atom })
    }

    /// The private brand of `atom` that function `function` of the running program, whose
    /// frame would capture from `environment`, names when it has no binding sites: the home a
    /// run of it with a frame found (`private_name_home`'s memo), else the initialized home
    /// binding its static name binding reads from `environment` (`direct_capture`'s read), as
    /// an arrow field's closure of each new instance finds its class's. `None` leaves the
    /// access to the general path, which finds the home.
    pub(in crate::vm) fn memoized_private_brand(
        &self,
        p: &ResidualProgram,
        environment: Value,
        function: u32,
        atom: Atom,
    ) -> Option<PrivateBrand> {
        let body = p
            .function_get(function as usize)
            .filter(|body| body.binding_sites.is_empty())?;
        let key = PrivateHomeKey {
            environment,
            program: self.active.program,
            function,
            name: atom,
        };
        if let Some(home) = self.private.homes.get(&key) {
            return Some(PrivateBrand {
                home: *home,
                name: atom,
            });
        }
        self.captured_private_brand(body, environment, atom)
    }

    /// The brand of the private name `atom` that `body` binds as a capture from `environment`, when it does.
    fn captured_private_brand(
        &self,
        body: &crate::bytecode::Function,
        environment: Value,
        atom: Atom,
    ) -> Option<PrivateBrand> {
        let binding = body
            .name_bindings
            .get(atom)
            .filter(|binding| binding.kind == crate::bytecode::LexicalBindingKind::PrivateName)?;
        let crate::bytecode::EvalBindingLocation::Capture { depth, slot } = binding.location else {
            return None;
        };
        let (slots, root) = self.environment_capture_slots(environment, false, depth)?;
        Some(PrivateBrand {
            home: self.owned_capture(slots, root, slot)?,
            name: atom,
        })
    }

    /// The private method or accessor that `object`, which carries `brand`, reads at lane site
    /// `site`: the element the site recorded under the brand's home (`PrivateSiteHomes::element`), else the one `[[Get]]`'s walk of the
    /// object's chain meets, recorded for the next read. `None` leaves the read to the general
    /// path: a missing getter, a proxy on the chain, or a site without a recorded home.
    pub fn site_private_element(
        &self,
        site: usize,
        brand: PrivateBrand,
        object: Value,
    ) -> Option<super::super::private_site_home::PrivateElement> {
        use super::super::private_site_home::PrivateElement;
        if let Some(element) = self.private.site_homes.element(site, brand.home) {
            return Some(element);
        }
        let key = PropertyKey::string(brand.name);
        let mut link = object;
        let element = loop {
            if matches!(self.heap.get(link), Some(Cell::Proxy { .. })) {
                return None;
            }
            if let Some(attributes) = self.property_attributes(link, key) {
                break if attributes.accessor {
                    PrivateElement::Getter(attributes.getter?)
                } else {
                    PrivateElement::Method(self.own_property(link, brand.name)?)
                };
            }
            link = self.object_data(link)?.proto();
            if link.is_null() {
                return None;
            }
        };
        self.private
            .site_homes
            .record_element(site, brand.home, element);
        Some(element)
    }

    /// `private_field_value` through `memoized_private_brand`.
    pub fn memoized_private_field_value(
        &self,
        p: &ResidualProgram,
        environment: Value,
        function: u32,
        target: Value,
        atom: Atom,
    ) -> Option<Value> {
        let brand = self.memoized_private_brand(p, environment, function, atom)?;
        self.private_field(target, brand)
    }

    /// `set_private_field_value` through `memoized_private_brand`.
    pub fn memoized_private_field_store(
        &mut self,
        p: &ResidualProgram,
        environment: Value,
        function: u32,
        (target, atom): (Value, Atom),
        value: Value,
    ) -> bool {
        self.memoized_private_brand(p, environment, function, atom)
            .is_some_and(|brand| self.set_private_field(target, brand, value))
    }

    /// The store of private field `atom` of `target` under the running frame's home for the
    /// name: `false` for a target without the field, or whose element is a method or
    /// accessor, which the general path throws for or calls.
    pub fn set_private_field_value(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        atom: Atom,
        value: Value,
    ) -> bool {
        let Some(home) = self.private_name_home(p, atom) else {
            return false;
        };
        self.set_private_field(target, PrivateBrand { home, name: atom }, value)
    }

    /// Whether `object` may gain a private element: always, unless the host applies
    /// non-extensibility to private elements (`HostProfile::nonextensible_applies_to_private`).
    pub fn private_element_addable(&self, object: &Object) -> bool {
        object.is_extensible(&self.heap.extras_arena) || !self.profile.nonextensible_applies_to_private
    }

    /// `initialize_private_field` where it defines the field: an object that may gain a private element
    /// and lacks this one. `false`, nothing written, where `initialize_private_field` raises.
    pub fn defined_private_field(
        &mut self,
        target: Value,
        home: Value,
        atom: Atom,
        value: Value,
    ) -> bool {
        self.object_data(target)
            .is_some_and(|object| self.private_element_addable(object))
            && self.add_private_field(target, PrivateBrand { home, name: atom }, value)
    }

    pub fn initialize_private_field(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        home: Value,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        if self.defined_private_field(target, home, atom, value) {
            return Ok(());
        }
        let Some(addable) = self
            .object_data(target)
            .map(|object| self.private_element_addable(object))
        else {
            return Err(self.expected_error(p, Expected::CannotAddPrivateFieldToANonObject));
        };
        if !addable {
            return Err(self.expected_error(p, Expected::CannotAddPrivateFieldToANonExtensibleObject));
        }
        let name = self.private_display_name(atom);
        Err(self.type_error(p, PrivateRefusal::DuplicateField { name }.message()))
    }

    /// `MarkPrivateName`: brands `object` with private method name `atom` of the class home
    /// `home` (PrivateMethodOrAccessorAdd), which raises for a non-extensible object or one
    /// already branded; the class itself, as its own home, takes its static methods' brand.
    /// `mark_private_name` where it brands: the class itself, or an object that may gain a private element
    /// and is not branded yet. `false`, nothing written, where `mark_private_name` raises.
    pub fn marked_private_name(&mut self, object: Value, home: Value, atom: Atom) -> bool {
        let brand = PrivateBrand { home, name: atom };
        let branded = self.has_private_name(object, brand);
        let markable = object == home
            || !branded
                && self
                    .object_data(object)
                    .is_some_and(|data| self.private_element_addable(data));
        if markable && !branded {
            self.add_private_name(object, brand);
        }
        markable
    }

    pub fn mark_private_name(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        home: Value,
        atom: Atom,
    ) -> Result<(), JsError> {
        if self.marked_private_name(object, home, atom) {
            return Ok(());
        }
        // Refused: an object that may gain a private element is branded already.
        let addable = self
            .object_data(object)
            .is_some_and(|data| self.private_element_addable(data));
        if addable {
            let class = self.private_class_name(home);
            return Err(self.type_error(p, PrivateRefusal::DuplicateMethods { class }.message()));
        }
        Err(self.expected_error(p, Expected::CannotAddPrivateMethodToANonExtensibleObject))
    }

    /// The brand check of `atom` on `target`, whose refusal is the TypeError of `access`.
    pub(in crate::vm) fn check_private_brand(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        atom: Atom,
        access: PrivateAccess,
    ) -> Result<(), JsError> {
        if self.has_private_brand(p, target, atom) {
            return Ok(());
        }
        Err(self.private_access_error(p, target, atom, access))
    }

    pub(in crate::vm) fn has_private_brand(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        atom: Atom,
    ) -> bool {
        self.private_brand_home(p, target, atom).is_some()
    }

    /// The home object of `target`'s private name `atom` as seen from the running frame,
    /// if `target` carries it.
    pub(in crate::vm) fn private_brand_home(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        atom: Atom,
    ) -> Option<Value> {
        let home = self.private_name_home(p, atom)?;
        self.has_private_name(target, PrivateBrand { home, name: atom })
            .then_some(home)
    }

    /// The home object that declares private name `atom` for the running frame: the nearest
    /// eval-introduced private binding, otherwise the first visible class home declaring the
    /// name. It depends on the frame's function and environment chain, never on the target,
    /// so a found home is memoized while that environment lives.
    pub(in crate::vm) fn private_name_home(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
    ) -> Option<Value> {
        let frame_index = self.frames.len().checked_sub(1)?;
        let owner = VarOwner::Frame(frame_index);
        let start = self.captured_parent_environment(self.owner_view(owner));
        let key = PrivateHomeKey {
            environment: start,
            program: self.frames[frame_index].program,
            function: self.frames[frame_index].function,
            name: atom,
        };
        if let Some(home) = self.cached_or_bound_private_home(p, owner, key, atom) {
            return home;
        }
        let frame_function = self.frames[frame_index].function;
        self.private_home_in_chain(p, start, frame_function, key, atom)
    }

    /// The answer `private_name_home` reads from the frame's own bindings: the cached home for
    /// `key`, or the home that a private name binding of `owner` holds. `None` where neither
    /// applies and the search goes along the environment chain.
    fn cached_or_bound_private_home(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        key: PrivateHomeKey,
        atom: Atom,
    ) -> Option<Option<Value>> {
        // Without binding sites no eval-introduced private binding is in reach, so the name
        // bindings resolve the same initialized home whenever the closure's environment chain
        // is the same.
        let static_bindings = p
            .function_get(key.function as usize)
            .is_some_and(|function| function.binding_sites.is_empty());
        if static_bindings && let Some(home) = self.private.homes.get(&key) {
            return Some(Some(*home));
        }
        if let Some(binding) = self.name_binding(self.owner_view(owner), atom)
            && binding.kind == crate::bytecode::LexicalBindingKind::PrivateName
        {
            let home = self.load_name_binding(p, owner, binding).ok();
            if static_bindings && let Some(home) = home {
                self.private.homes.insert(key, home);
            }
            return Some(home);
        }
        self.private.homes.get(&key).map(|home| Some(*home))
    }

    pub(in crate::vm) fn get_private_proxy_field(
        &mut self,
        p: &ResidualProgram,
        proxy: Value,
        atom: Atom,
    ) -> Result<Value, JsError> {
        if let Some(value) = self.private_field_value(p, proxy, atom) {
            return Ok(value);
        }
        let Some(home) = self.private_brand_home(p, proxy, atom) else {
            return Err(self.private_access_error(p, proxy, atom, PrivateAccess::Read));
        };
        if let Some(value) = self.own_property(proxy, atom) {
            return Ok(value);
        }
        if let Some(attributes) = self.property_accessor(home, atom) {
            let Some(getter) = attributes.getter else {
                return Err(self.private_missing_getter_error(p, atom));
            };
            return self.call_value(p, getter, proxy, &[]);
        }
        // Methods live on the home object, which does not carry its own brand.
        self.own_property(home, atom)
            .ok_or_else(|| self.private_access_error(p, proxy, atom, PrivateAccess::Read))
    }
}
