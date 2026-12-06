//! error objects: the names a call site reports (method, type and function names).

use super::*;

impl Vm {
    pub(super) fn call_site_method_name(
        &mut self,
        record: &CallSiteRecord,
    ) -> Result<Option<JsString>, JsError> {
        let CallSiteName::Callable(function) = record.name else {
            return Ok(None);
        };
        if record.this_value.is_null() || record.this_value.is_undefined() {
            return Ok(None);
        }
        let receiver = self.box_object(record.this_value)?;
        if let Some(original) = self.original_function_name(function)
            && let Some(name) = self.original_method_name(receiver, function, original)
        {
            return Ok(Some(name));
        }
        Ok(self
            .unique_method_key(receiver, function)
            .map(|name| self.atom_value(name)))
    }

    /// The callee's original name, as a method of `receiver` under that name (an accessor's name
    /// without its `get `/`set ` prefix), when the receiver's chain holds it for `function`.
    fn original_method_name(
        &mut self,
        receiver: Value,
        function: Value,
        original: Atom,
    ) -> Option<JsString> {
        let name = self.atom_value(original);
        let units = name.units();
        let accessor_prefix = ["get ", "set "]
            .into_iter()
            .find(|prefix| units.iter().take(prefix.len()).eq(prefix.encode_utf16()));
        let name = if let Some(prefix) = accessor_prefix {
            JsString::from_unit_run(units.slice(prefix.len()..units.len()))
        } else {
            name
        };
        let key = self.lookup_js_atom(&name)?;
        let mut current = receiver;
        while let Some(object) = self.object_data(current) {
            if self.proxy_parts(current).is_some() {
                break;
            }
            if let Some(matches) = self.call_site_property_matches(current, key, function) {
                if matches {
                    return Some(name);
                }
                break;
            }
            current = object.proto();
        }
        None
    }

    /// The one enumerable named key of `receiver`'s chain that holds `function`, when no other
    /// key of the chain does (`None` for none, or for several).
    fn unique_method_key(&self, receiver: Value, function: Value) -> Option<Atom> {
        let mut found = None;
        let mut current = receiver;
        while let Some(object) = self.object_data(current) {
            if self.proxy_parts(current).is_some() {
                break;
            }
            let prototype = object.proto();
            for key in self.own_named_keys(current) {
                if self.atom_class(key).contains(AtomClass::ARRAY_INDEX)
                    || self
                        .property_attributes(current, PropertyKey::string(key))
                        .is_some_and(|attributes| !attributes.enumerable)
                {
                    continue;
                }
                if self.call_site_property_matches(current, key, function) == Some(true) {
                    if found.is_some_and(|previous| previous != key) {
                        return None;
                    }
                    found = Some(key);
                }
            }
            current = prototype;
        }
        found
    }

    pub(super) fn call_site_type_name(
        &mut self,
        record: &CallSiteRecord,
    ) -> Result<Option<JsString>, JsError> {
        let receiver = record.this_value;
        if record.is_constructor
            || receiver.is_null()
            || receiver.is_undefined()
            || self
                .realm
                .intrinsics
                .function_constructors
                .contains_key(&(receiver, Native::Function))
        {
            return Ok(None);
        }
        let receiver = self.box_object(receiver)?;
        if self.proxy_parts(receiver).is_some() {
            return Ok(Some(JsString::from_str("Proxy")));
        }
        if matches!(self.core.heap.function(receiver), Some(FunctionRecord { kind, .. }) if !matches!(kind, FunctionKind::Native(Native::FunctionBoundCall)))
            && let Some(name) = self.debug_function_name(receiver)
            && !name.units().is_empty()
        {
            return Ok(Some(name));
        }
        Ok(self.constructor_name(receiver))
    }

    pub(in crate::vm) fn call_site_name(&self, record: &CallSiteRecord) -> Option<JsString> {
        let name = match &record.name {
            CallSiteName::Callable(function) => self.debug_function_name(*function),
            CallSiteName::Static(name) => Some(name.clone()),
            CallSiteName::Anonymous => None,
        };
        name.filter(|name| !name.units().is_empty()).or_else(|| {
            record
                .eval_origin
                .as_ref()
                .map(|_| JsString::from_str("eval"))
        })
    }
}
