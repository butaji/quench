//! Object literals that are one allocation of their site's shape (`MakeObject2`, `MakeObjectLiteral`).
use super::*;
use rustc_hash::FxHashSet;
use smallvec::SmallVec;

/// The most data properties one `MakeObjectLiteral` window of registers holds; a longer
/// literal defines its fields one by one, so its registers stay within the encoded domain.
const OBJECT_LITERAL_WINDOW_MAX: usize = SET_THIS_REGISTER as usize / 4;

impl FunctionCompiler<'_, '_> {
    /// Compiles `value` into `dst` as one allocation of a site's shape when its fields are static
    /// data fields with distinct keys, after a leading `__proto__: null` (whose site's objects
    /// have no prototype); whether it did.
    pub(super) fn site_literal(&mut self, dst: Register, value: &ObjectExpression<'_>) -> bool {
        let (prototype, fields) = match value.properties.split_first() {
            Some((ObjectPropertyKind::ObjectProperty(first), rest))
                if Self::is_object_literal_prototype(first)
                    && matches!(first.value, Expression::NullLiteral(_)) =>
            {
                (LiteralPrototype::Null, rest)
            }
            _ => (LiteralPrototype::Object, value.properties.as_slice()),
        };
        let Some(properties) = Self::static_object_data_properties(fields) else {
            return false;
        };
        // A shape gains only keys it lacks; `{ a, a }` defines one property.
        let mut keys = FxHashSet::default();
        if !properties.iter().all(|(_, key)| keys.insert(*key)) {
            return false;
        }
        match properties.len() {
            crate::bytecode::INLINE_OBJECT_SITE_ATOMS => {
                self.pair_literal(dst, &properties, prototype)
            }
            // An empty window is only a `__proto__: null` literal's: an ordinary `{}` is `vm.object()`.
            0 if prototype == LiteralPrototype::Object => return false,
            count if count <= OBJECT_LITERAL_WINDOW_MAX => {
                self.window_literal(dst, &properties, prototype)
            }
            _ => return false,
        }
        true
    }

    /// The data properties of `properties` with their static keys, when each is a plain data field:
    /// an initializer that is not a method, not `__proto__`, and not an anonymous function that
    /// takes its name from the key, keyed by a name, a string (`["x"]` computes the key `"x"`) or
    /// an index (`site_key`).
    pub(super) fn static_object_data_properties<'property, 'ast>(
        properties: &'property [ObjectPropertyKind<'ast>],
    ) -> Option<Vec<(&'property ObjectProperty<'ast>, &'property str)>> {
        properties
            .iter()
            .map(|property| match property {
                ObjectPropertyKind::ObjectProperty(property)
                    if property.kind == PropertyKind::Init
                        && !property.method
                        && !Self::is_object_literal_prototype(property)
                        && !Self::anonymous_function_definition(&property.value) =>
                {
                    Some((&**property, Self::site_key(&property.key)?))
                }
                _ => None,
            })
            .collect()
    }

    /// The property key of a static key: a name or string's own text, and an integer index's
    /// text where the source writes it as `ToString` would (`1`, not `0x1` or `1.0`), the canonical
    /// index atom an index key's shape property is keyed by.
    fn site_key<'k>(key: &'k PropertyKey<'k>) -> Option<&'k str> {
        match key {
            PropertyKey::NumericLiteral(number) => {
                let raw = number.raw?.as_str();
                let index = number.value as u32;
                (f64::from(index) == number.value && raw == index.to_string()).then_some(raw)
            }
            key => Self::static_key(key),
        }
    }

    /// The index of a new object literal site of keys `atoms` and prototype `prototype`.
    pub(super) fn object_site(
        &mut self,
        atoms: SmallVec<[Atom; crate::bytecode::INLINE_OBJECT_SITE_ATOMS]>,
        prototype: LiteralPrototype,
    ) -> u32 {
        let sites = &mut self.owner.sites.object_sites;
        sites.push(ObjectSite { atoms, prototype });
        (sites.len() - 1) as u32
    }

    fn site_atoms(
        &mut self,
        properties: &[(&ObjectProperty<'_>, &str)],
    ) -> SmallVec<[Atom; crate::bytecode::INLINE_OBJECT_SITE_ATOMS]> {
        properties
            .iter()
            .map(|(_, key)| self.owner.atom(key))
            .collect()
    }

    /// Two fields: `MakeObject2` defines both at once from their value registers.
    fn pair_literal(
        &mut self,
        dst: Register,
        properties: &[(&ObjectProperty<'_>, &str)],
        prototype: LiteralPrototype,
    ) {
        let [(first, _), (second, _)] = properties else {
            unreachable!("a pair literal has two fields")
        };
        let first_value = self.expression(&first.value);
        let second_value = self.expression(&second.value);
        let atoms = self.site_atoms(properties);
        let site = self.object_site(atoms, prototype);
        self.emit(Op::MakeObject2, dst, first_value, second_value, site);
    }

    /// Any other count: the values are computed into a register window one `MakeObjectLiteral`
    /// defines; a one-field literal is the same allocation, never an empty object and a definition.
    fn window_literal(
        &mut self,
        dst: Register,
        properties: &[(&ObjectProperty<'_>, &str)],
        prototype: LiteralPrototype,
    ) {
        let atoms = self.site_atoms(properties);
        let site = self.object_site(atoms, prototype);
        let count = properties.len() as u16;
        let value_registers = (0..count).map(|_| self.reg()).collect::<Vec<_>>();
        // Each value's temporaries are dead once it moves into its register.
        let temporaries = self.next_reg;
        for ((property, _), destination) in properties.iter().zip(value_registers.iter()) {
            self.next_reg = temporaries;
            self.expression_into(&property.value, *destination);
        }
        self.next_reg = temporaries;
        // An empty window names no register; its base is the result's.
        let base = value_registers.first().copied().unwrap_or(dst);
        self.emit(Op::MakeObjectLiteral, dst, base, count, site);
    }
}
