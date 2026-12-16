use quench_runtime::staged::Arenas;
use super::*;

/// The by-name load's binding as the row asks for it: the global `undefined` is a constant; any
/// other is the lane's own read (`GlobalFrame::global_read`) of what its record resolved.
impl<const ACC: u8> quench_runtime::staged::GlobalFrame<Concrete<Arenas>> for LaneFrame<ACC> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn global_binding(&mut self, _proof: &()) -> GlobalBinding {
        match self.host.and_then(|host| host.name) {
            Some(NameBinding::Undefined) => GlobalBinding::Constant(Value::UNDEFINED),
            _ => GlobalBinding::Dynamic,
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn global_constant(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        destination: Register,
        value: Value,
    ) -> Option<()> {
        self.registers.set(destination, value);
        Some(())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn global_read(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        destination: Register,
        atom: Atom,
        _site: u16,
        _ty: Type,
        _proof: (),
    ) -> Option<()> {
        let host = self.host?;
        let Some(NameBinding::Read(read)) = host.name else {
            return None;
        };
        // SAFETY: the reader was made for the lane context this frame runs in.
        let value = unsafe { super::lane_values::name_value_in_lane(host.cx, read, atom) }?;
        self.registers.set(destination, value);
        Some(())
    }

    /// `LoadNameTypeof`'s read of the name: the binding's value, where the binding answers it. An
    /// absent name answers nothing, which the row's miss settles (`typeof` reads it as `undefined`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn global_typeof(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        destination: Register,
        atom: Atom,
        _site: u16,
    ) -> Option<()> {
        let host = self.host?;
        let value = match host.name? {
            NameBinding::Undefined => Value::UNDEFINED,
            // SAFETY: the reader was made for the lane context this frame runs in.
            NameBinding::Read(read) => {
                unsafe { super::lane_values::name_value_in_lane(host.cx, read, atom) }?
            }
        };
        self.registers.set(destination, value);
        Some(())
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn global_write(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _source: Register,
        _site: u16,
        value: u64,
        _initialize: bool,
    ) -> Option<()> {
        let GlobalStore { cx, hint } = self.global_store?;
        // SAFETY: the store was made for the lane context this frame runs in.
        unsafe { global_name_store(cx, hint, Value::from_bits(value)) }.then_some(())
    }

    /// `LoadGlobalLexical`'s read in the lane context (`global_lexical_in_lane`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn global_lexical_declared(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        declaration: u32,
    ) -> Option<(u64, Boxing)> {
        let host = self.host?;
        // SAFETY: the host's context is the running lane's.
        let value = unsafe { global_lexical_in_lane(host.cx, declaration) }?;
        Some((value.to_bits(), Boxing::Value))
    }

    /// A non-initializing `StoreGlobalLexical`'s write in the lane context (`global_lexical_assign_in_lane`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn global_lexical_assign(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        declaration: u32,
        source: Register,
    ) -> Option<u64> {
        let host = self.host?;
        let value = self.read_value(source);
        // SAFETY: the host's context is the running lane's.
        unsafe { global_lexical_assign_in_lane(host.cx, declaration, value) }
            .then_some(value.to_bits())
    }
}
