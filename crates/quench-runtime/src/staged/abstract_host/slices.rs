//! A dense input slice is a fresh array. With nonnegative bounds its
//! element i is input[start + i] whenever start + i is below end.
//! An input shorter than that already answers undefined at that index.
use super::*;
use crate::Value;
use crate::heap::Native;
use crate::staged::abstract_stage::Site;
use crate::vm::native_rows::Holder;

pub(in crate::staged) fn fixed_index(key: Slot) -> Option<u32> {
    let range = key.ty.int_range()?;
    (range.min == range.max).then(|| u32::try_from(range.min).ok())?
}

fn bound(arg: Option<&Slot>) -> Option<Value> {
    match arg {
        None => Some(Value::UNDEFINED),
        Some(slot) if slot.ty == Type::language(ValueType::Undefined) => Some(Value::UNDEFINED),
        Some(slot) => Some(Value::integer(i32::try_from(fixed_index(*slot)?).ok()?)),
    }
}

impl Abstract {
    /// Recheck every dependency when a later write or release reaches it.
    pub(in crate::staged) fn pristine(&mut self, site: Site) -> bool {
        self.watch(Location::Object(site));
        !self.escaped()
            && !self.objects.released.contains(site as usize)
            && !self.objects.modified.contains(site as usize)
            && !self.objects.links.contains_key(&site)
            && self.objects.fields(site).next().is_none()
    }

    /// The host supplied every indexed property as own data. Preserve
    /// ArrayCreate only while its constructor and species lookup are intact.
    fn dense_input(&mut self, receiver: Slot) -> bool {
        if self.host_value(receiver) != Some(HostObject::Arguments) {
            return false;
        }
        let source = self.sites(receiver.value)[0];
        let prototype = self.holder_site(Holder::ArrayPrototype);
        let constructor = self.holder_site(Holder::ArrayConstructor);
        self.pristine(source) && self.pristine(prototype) && self.pristine(constructor)
    }

    /// Use the same range as the VM at the maximum input length. A
    /// negative bound depends on the actual length and cannot use this rule.
    pub(in crate::staged) fn input_slice(
        &mut self,
        at: (u32, u32),
        callee: Slot,
        receiver: Slot,
        args: &[Slot],
    ) -> Option<(Effect, Slot)> {
        let &[site] = self.sites(callee.value) else {
            return None;
        };
        if callee.ty != Type::language(ValueType::Function)
            || self.sites[site as usize].0 != Position::Native(Native::ArraySlice)
            || !self.dense_input(receiver)
        {
            return None;
        }
        let bounds = [bound(args.first())?, bound(args.get(1))?];
        let range = crate::staged::array_slice::dense_range(&bounds, i32::MAX as usize)?;
        let result = self.host_object(HostObject::ArgumentSlice {
            at,
            start: range.start as u32,
            end: range.end as u32,
        });
        let effect = if self.pristine(self.sites(result.value)[0]) {
            Effect::Virtual
        } else {
            Effect::Callee(callee)
        };
        Some((effect, result))
    }
}
