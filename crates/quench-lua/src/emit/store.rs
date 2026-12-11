//! Assignments. A table holds no nil values (§2.5.7), and under an `__index` table, which is
//! the table's prototype, an own nil would shadow the inherited value; so a store whose value
//! is statically nil runs through the library (`$storeNil`), which removes such a key. Any
//! other store is the bare JS assignment: a nil that only arrives at run time stays an own
//! undefined, which reads as nil except where an `__index` table also defines the key.

use super::{local_name, name_key, property, string_literal, Emitter, Ty};
use crate::ast::Expr;
use crate::Error;

/// A store target whose object and key are already evaluated (for multiple assignment).
pub(super) enum Place {
    Local(String),
    Global(String),
    /// Object, property suffix, and the key's value.
    Field(String, String, String),
    Dynamic(String, String),
}

/// `object<suffix> = value`, where `key` is the suffix's key; a statically nil value removes it.
fn field_store(object: &str, suffix: &str, key: &str, value: &str, nil: bool) -> String {
    if nil { format!("$storeNil({object}, {key})") } else { format!("{object}{suffix} = {value}") }
}

/// A store under a key of any type: string and number keys are properties, others hashed.
fn dynamic_store(object: &str, key: &str, value: &str, nil: bool) -> String {
    let field = field_store(object, &format!("[{key}]"), key, value, nil);
    format!("$keyed({key}) ? {field} : $hset({object}, {key}, {value})")
}

impl Emitter<'_> {
    /// Evaluate a store target's object and key into temporaries (for multiple assignment).
    pub(super) fn place(&mut self, target: &Expr, out: &mut String) -> Result<Place, Error> {
        Ok(match target {
            Expr::Local(var) => Place::Local(local_name(var)),
            Expr::Global(name) => Place::Global(name.clone()),
            Expr::Index(object, key) => {
                let o = self.temp();
                out.push_str(&format!("{o} = {};\n", self.expr(object)?));
                if let Some(bytes) = name_key(key) {
                    return Ok(Place::Field(o, property(bytes), string_literal(bytes)));
                }
                let k = self.temp();
                out.push_str(&format!("{k} = {};\n", self.expr(key)?));
                if self.stored_bare(key) { Place::Field(o, format!("[{k}]"), k) } else { Place::Dynamic(o, k) }
            }
            _ => return Err(Error::new(0, "cannot assign")),
        })
    }

    /// Store `value` (statically nil when `nil`) into an evaluated place.
    pub(super) fn store_place(&mut self, place: Place, value: String, nil: bool) -> String {
        match place {
            Place::Local(name) => format!("{name} = {value}"),
            Place::Global(name) => self.global_store(&name, &value, nil),
            Place::Field(object, suffix, key) => field_store(&object, &suffix, &key, &value, nil),
            Place::Dynamic(object, key) => format!("({})", dynamic_store(&object, &key, &value, nil)),
        }
    }

    /// Whether a store under `key` is the bare JS assignment: the key is a number other than
    /// NaN, which `$hset` rejects (§2.5.7).
    fn stored_bare(&self, key: &Expr) -> bool {
        self.ty(key) == Ty::Num && self.facts.is_ordered(key)
    }

    fn global_store(&self, name: &str, value: &str, nil: bool) -> String {
        let key = string_literal(name.as_bytes());
        field_store(&self.globals(), &property(name.as_bytes()), &key, value, nil)
    }

    /// A single assignment `target = value`, operands in Lua's order.
    pub(super) fn store(&mut self, target: &Expr, value: &Expr) -> Result<String, Error> {
        let nil = self.ty(value) == Ty::Nil;
        let value = self.expr(value)?;
        match target {
            Expr::Index(object, key) if name_key(key).is_none() && !self.stored_bare(key) => {
                let (o, k, v) = (self.temp(), self.temp(), self.temp());
                let object = self.expr(object)?;
                let key = self.expr(key)?;
                Ok(format!("{o} = {object}, {k} = {key}, {v} = {value}, {}", dynamic_store(&o, &k, &v, nil)))
            }
            Expr::Index(object, key) => {
                let object = self.expr(object)?;
                let (suffix, key) = match name_key(key) {
                    Some(bytes) => (property(bytes), string_literal(bytes)),
                    None => {
                        let key = self.expr(key)?;
                        (format!("[{key}]"), key)
                    }
                };
                Ok(field_store(&object, &suffix, &key, &value, nil))
            }
            Expr::Local(var) => Ok(format!("{} = {value}", local_name(var))),
            Expr::Global(name) => Ok(self.global_store(name, &value, nil)),
            _ => Err(Error::new(0, "cannot assign")),
        }
    }
}
