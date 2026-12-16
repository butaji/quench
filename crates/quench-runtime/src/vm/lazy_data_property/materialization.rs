//! lazy data property: materialization.

use super::*;

/// A global held for `unnamed_global_functions`: its pending group, its names and its functions.
type HeldGlobal = (Option<Value>, Vec<String>, Vec<Value>);

/// A listener entry is a listener and its argument: a pair of values.
const LISTENER_PAIR_LEN: usize = 2;

impl Vm {
    /// The value a binding holds, reading a pending lazy member (`pending_lazy_data_property`)
    /// as the member: its group materializes, and the binding then holds the member's value.
    pub(in crate::vm) fn resolve_pending_binding(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        let Some(member) = self.lazy_member(value) else {
            return Ok(value);
        };
        let group = self.member_slot(member, MemberSlot::Group);
        let holder = self
            .heap
            .environment_slot(group, GroupSlot::Holder as usize)
            .unwrap_or(Value::UNDEFINED);
        self.with_call_roots([value, member, group, holder], |vm| {
            vm.materialize_lazy_group(p, group)?;
            let key = vm.lazy_member_key(member)?;
            vm.get_lazy_key(p, holder, key, holder)
        })
    }

    /// Materializes `holder`'s member `key` when a binding stands for it, before script
    /// writes or deletes it (Node's snapshot keeps the member's value).
    pub(in crate::vm) fn materialize_watched_lazy_member(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        key: PropertyKey,
    ) -> Result<(), JsError> {
        if self.watched_lazy_member(holder, key) {
            self.materialize_lazy_data_property(p, holder, key)?;
        }
        Ok(())
    }

    /// Materializes the pending groups whose initializers add keys to `holder`, before an
    /// operation that observes its complete key list (`GroupSlot::CompletesKeys`).
    pub(in crate::vm) fn complete_lazy_keys(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
    ) -> Result<(), JsError> {
        let completes = |vm: &Self, group: Value| {
            vm.heap
                .environment_slot(group, GroupSlot::CompletesKeys as usize)
                == Some(Value::TRUE)
                && vm.lazy_group_state(group) == Phase::Cold
        };
        let groups = self
            .lazy_data_properties(holder)
            .map(|(_, group)| group)
            .filter(|&group| completes(self, group))
            .collect::<Vec<_>>();
        for group in groups {
            self.materialize_lazy_group(p, group)?;
        }
        Ok(())
    }

    /// Prefetches the lazy groups of the global object that a loaded program reads by name
    /// (`console`): a run saved at rest (`crate::Runtime::snapshot_at_rest`) builds them
    /// once, where every start of its image would otherwise build the value on the name's
    /// first read: the saved realm holds the data property instead. A group whose building
    /// reads a dynamic input is the host's to refuse, as any other host operation is.
    pub(crate) fn prefetch_named_lazy_globals(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        let globals = self.realm.globals;
        for atom in self.residual_name_loads() {
            let key = PropertyKey::string(atom);
            // A group whose initializer the host keeps from a run saved at rest stays pending.
            while let Some(group) = self.lazy_data_group(globals, key) {
                let initializer = self
                    .heap
                    .environment_slot(group, GroupSlot::Initializer as usize)
                    .unwrap_or(Value::UNDEFINED);
                let settles = self
                    .heap
                    .function(initializer)
                    .filter(|function| {
                        function.kind() == FunctionKind::Native(Native::HostFunction)
                    })
                    .and_then(|function| self.host_operation_index(function.env))
                    .is_none_or(|index| self.host.settles_at_rest(index as usize));
                if self.lazy_group_state(group) != Phase::Cold || !settles {
                    break;
                }
                self.materialize_lazy_group(p, group)?;
            }
        }
        Ok(())
    }

    /// Materializes `holder`'s own property `key` when it is a lazy data property, so a
    /// reflective operation observes its data descriptor.
    pub fn materialize_lazy_data_property(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        key: PropertyKey,
    ) -> Result<(), JsError> {
        while let Some(group) = self.lazy_data_group(holder, key) {
            if self.lazy_group_state(group) != Phase::Cold {
                break;
            }
            // One bootstrap layer may replace its member with a different lazy
            // group. Reflection must observe the final data property, while a
            // running group still keeps the existing reentrancy behavior.
            self.materialize_lazy_group(p, group)?;
        }
        Ok(())
    }

    pub(super) fn materialize_lazy_group(
        &mut self,
        p: &ResidualProgram,
        group: Value,
    ) -> Result<(), JsError> {
        demand_held::<GuestGroup, _>(&mut GroupStore { vm: self, program: p }, &group)
    }

    /// Runs `group`'s initializer: the block's `materialize` (`GuestGroup`).
    pub(super) fn build_lazy_group(&mut self, p: &ResidualProgram, group: Value) -> Result<(), JsError> {
        let holder = self.group_slot(group, GroupSlot::Holder);
        let initializer = self.group_slot(group, GroupSlot::Initializer);
        self.with_call_roots([group, holder, initializer], |vm| {
            // The bindings standing for pending members receive their values once the
            // group is defined.
            let watched = vm
                .lazy_group_keys(group)?
                .into_iter()
                .filter_map(|key| {
                    let member = vm.lazy_member(vm.lazy_data_accessor(holder, key)?)?;
                    let listeners = vm.member_slot(member, MemberSlot::Listeners);
                    (!listeners.is_undefined()).then_some((key, listeners))
                })
                .collect::<Vec<_>>();
            let roots = watched
                .iter()
                .map(|(_, listeners)| *listeners)
                .collect::<Vec<_>>();
            vm.with_call_roots(roots, |vm| {
                vm.enter_startup_intrinsics(p)?;
                let initialized = vm.run_lazy_initializer(p, holder, group, initializer);
                let left = vm.leave_startup_intrinsics(p);
                initialized.and(left)?;
                vm.notify_lazy_listeners(p, holder, watched)
            })
        })
    }

    /// Runs the group's `initializer` after the members it redefines are removed, so the holder
    /// ends as the initializer leaves it.
    fn run_lazy_initializer(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        group: Value,
        initializer: Value,
    ) -> Result<(), JsError> {
        // Entering the startup intrinsics put back any member script had replaced.
        let keys = self.lazy_group_keys(group)?;
        // The initializer is called with the holder and the group's first key, so one
        // initializer serves many one-member groups, each building only the member it names
        // (`NativeContext::define_lazy_members_each_rooted`).
        let first = match keys.first() {
            Some(&key) => self.property_key_value(key),
            None => Value::UNDEFINED,
        };
        // Last defined first: each removal of a redefined member then returns the
        // holder to the shape it had before adding it, where removing them front
        // first vacates slot after slot until the holder turns dictionary
        // (`Vm::delete_shape_property`), which no field cache serves:
        // `Buffer.prototype`'s 96 members made every Buffer method read a miss.
        for key in keys.into_iter().rev() {
            let redefined = self
                .lazy_data_accessor(holder, key)
                .and_then(|accessor| self.lazy_member(accessor))
                .is_some_and(|member| {
                    self.member_slot(member, MemberSlot::Redefined) == Value::TRUE
                });
            if redefined {
                self.remove_lazy_data_property(holder, key);
            } else {
                self.replace_lazy_data_property(holder, key, Value::UNDEFINED)?;
            }
        }
        self.with_call_roots([first], |vm| {
            vm.call_value(p, initializer, Value::UNDEFINED, &[holder, first])
        })
        .map(|_| ())
    }

    /// Gives each binding standing for a pending member of a materialized group the member's
    /// value, through the listeners it holds.
    fn notify_lazy_listeners(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        watched: Vec<(PropertyKey, Value)>,
    ) -> Result<(), JsError> {
        for (key, listeners) in watched {
            let PropertyKey::String(atom) = key else {
                continue;
            };
            let value = self.get_property(p, holder, atom)?;
            let entries = self
                .heap
                .array_elements(listeners)
                .map(|elements| elements.to_vec(self.heap.element_arena()))
                .unwrap_or_default();
            for &[listener, argument] in entries.as_chunks::<LISTENER_PAIR_LEN>().0 {
                self.with_call_roots([value], |vm| {
                    vm.call_value(p, listener, Value::UNDEFINED, &[argument, value])
                })?;
            }
        }
        Ok(())
    }

    /// The functions the global object holds only for globals no loaded program reads by name:
    /// per pending lazy group, its names and initializer; per other accessor, its name, getter
    /// and setter. Only code that names one of them, or reaches the global object, runs them.
    pub(in crate::vm) fn unnamed_global_functions(&self) -> Vec<(Vec<String>, Vec<Value>)> {
        let globals = self.realm.globals;
        let named = self.residual_name_loads();
        let mut held: Vec<HeldGlobal> = Vec::new();
        for atom in self.own_named_keys(globals) {
            if named.binary_search(&atom).is_err() {
                self.hold_unnamed_global(&mut held, atom);
            }
        }
        // A group any of whose names a loaded program reads stays held whole.
        held.retain(|(group, ..)| {
            group.is_none_or(|group| {
                named.iter().all(|&atom| {
                    self.lazy_data_group(globals, PropertyKey::string(atom)) != Some(group)
                })
            })
        });
        held.into_iter()
            .map(|(_, names, functions)| (names, functions))
            .collect()
    }

    /// Holds the unnamed global `atom` with the functions it stands for: its pending lazy
    /// group's initializer, or an accessor's getter and setter.
    fn hold_unnamed_global(&self, held: &mut Vec<HeldGlobal>, atom: Atom) {
        let globals = self.realm.globals;
        let key = PropertyKey::string(atom);
        let name = self.atom_name(atom).to_owned();
        if let Some(group) = self.lazy_data_group(globals, key) {
            let Some(initializer) = self.pending_group_initializer(group) else {
                return;
            };
            match held.iter_mut().find(|(known, ..)| *known == Some(group)) {
                Some((_, names, _)) => names.push(name),
                None => held.push((Some(group), vec![name], vec![initializer])),
            }
        } else if let Some(attributes) = self
            .property_attributes(globals, key)
            .filter(|attributes| attributes.accessor)
        {
            held.push((
                None,
                vec![name],
                attributes
                    .getter
                    .into_iter()
                    .chain(attributes.setter)
                    .collect(),
            ));
        }
    }

    /// The initializer of `group` while it is pending, which its first read would run.
    fn pending_group_initializer(&self, group: Value) -> Option<Value> {
        if self.lazy_group_state(group) != Phase::Cold {
            return None;
        }
        self.heap
            .environment_slot(group, GroupSlot::Initializer as usize)
    }

    /// The names the loaded programs' code reads, ascending.
    pub(super) fn residual_name_loads(&self) -> Vec<Atom> {
        let mut atoms = Vec::new();
        for program in self.programs.residuals() {
            for index in 0..program.function_count() {
                let Some(function) = program.function_get(index) else {
                    continue;
                };
                atoms.extend(
                    function
                        .instructions()
                        .filter(|instruction| instruction.op().loads_name())
                        .map(|instruction| instruction.atom_index()),
                );
            }
        }
        atoms.sort_unstable();
        atoms.dedup();
        atoms
    }
}
