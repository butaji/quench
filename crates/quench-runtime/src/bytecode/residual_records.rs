//! The residual program’s record access: constants, function records, and lowering.

#[allow(unused_imports)]
use super::*;

impl ResidualProgram {
    /// The index of Number constant `value` in the constant table, appended where the table holds none equal to it
    /// (bitwise, so `-0` and `0` stay apart) and has room; `None` where it has none: a value a build proved of the closed program becomes a `LoadConst`.
    #[inline]
    pub fn number_constant(&mut self, value: f64) -> Option<u32> {
        self.interned(
            |constant| matches!(constant, Constant::Number(number) if number.to_bits() == value.to_bits()),
            || Constant::Number(value),
        )
    }

    /// The index of String constant `text`, appended as `number_constant` appends: the key of an unrolled `for-in`.
    #[inline]
    pub fn string_constant(&mut self, text: &str) -> Option<u32> {
        self.interned(
            |constant| matches!(constant, Constant::String(held) if held.as_ref() == text),
            || Constant::String(text.into()),
        )
    }

    /// The index of the `undefined` constant, appended as `number_constant` appends.
    #[inline]
    pub fn undefined_constant(&mut self) -> Option<u32> {
        self.interned(
            |constant| matches!(constant, Constant::Undefined),
            || Constant::Undefined,
        )
    }

    /// The index of the first of String constants `texts`, consecutive as a `MakeConstArray` reads them: a run the
    /// table holds already, else one appended where the table has room (a folded `split` of constants).
    pub fn string_run(&mut self, texts: &[&str]) -> Option<u32> {
        let held = |at: usize| {
            texts.iter().enumerate().all(|(offset, text)| {
                matches!(self.constants.get(at + offset), Some(Constant::String(held)) if held.as_ref() == *text)
            })
        };
        let at = match (0..self.constants.len()).find(|at| held(*at)) {
            Some(at) => at,
            None => {
                if self.constants.spare() < texts.len()
                    && !self.constants.reserve_unshared(texts.len())
                {
                    return None;
                }
                self.constants
                    .append(texts.iter().map(|text| Constant::String((*text).into())));
                self.constants.len() - texts.len()
            }
        };
        u32::try_from(at).ok()
    }

    /// The index of the first constant `held` accepts, else of `made` appended where the table has room.
    fn interned(
        &mut self,
        held: impl Fn(&Constant) -> bool,
        made: impl FnOnce() -> Constant,
    ) -> Option<u32> {
        let at = match self.constants.iter().position(held) {
            Some(at) => at,
            None => {
                if self.constants.spare() == 0 && !self.constants.reserve_unshared(1) {
                    return None;
                }
                self.constants.append(std::iter::once(made()));
                self.constants.len() - 1
            }
        };
        u32::try_from(at).ok()
    }

    /// The keys, in order, of object literal `site`'s shape (`MakeObject2`, `MakeObjectLiteral`).
    #[inline]
    pub fn object_site_atoms(&self, site: usize) -> Option<&[Atom]> {
        self.object_sites
            .get(site)
            .map(|site| site.atoms.as_slice())
    }

    /// Original compiler text used by diagnostics and Function.prototype.toString.
    #[inline]
    pub fn source_text(&self) -> Option<&str> {
        self.source.as_ref().map(|source| source.text.as_ref())
    }

    /// The source from compiled byte `start` on, where a data script's literal starts
    /// (`LiteralStep::Json`); `None` when the program keeps no text there.
    #[inline]
    pub(crate) fn data_literal_text(&self, start: u32) -> Option<&str> {
        let source = self.source.as_ref()?;
        let text: &str = source.text.as_ref();
        text.get(start.checked_sub(source.base)? as usize..)
    }

    /// Resolve source-derived native error descriptions before publication.
    #[inline]
    pub fn freeze_native_diagnostics(&self) {
        crate::vm::freeze_call_sites(self);
    }
    /// The bindings a module's import declarations make, in source order; none for a script.
    #[inline]
    pub fn module_imports(&self) -> &[ModuleImportBinding] {
        &self.module_imports
    }
    /// The record of function `index`, compiled again from source on its first read when
    /// the program released it.
    #[inline(always)]
    pub fn function(&self, index: usize) -> &Function {
        let slot = &self.functions[index];
        match slot.record() {
            Some(function) => function,
            None => self.recompile_function(index),
        }
    }

    /// The pattern and flags constants of regular expression literal site `site` (`CreateRegExpLiteral`).
    pub fn regexp_literal_constants(&self, site: usize) -> Option<(u32, u32)> {
        let site = self.regexp_literal_sites.get(site)?;
        Some((site.pattern_constant, site.flags_constant))
    }

    /// `function`, for an index that may lie outside the table.
    #[inline(always)]
    pub fn function_get(&self, index: usize) -> Option<&Function> {
        (index < self.functions.len()).then(|| self.function(index))
    }

    /// What a call of `function` may do to a caller's proofs (`Function::call_effects`): unknown where the program holds
    /// no such function.
    pub fn call_effects(&self, function: u32) -> quench_rows::effects::CallEffects {
        self.function_get(function as usize)
            .map_or(quench_rows::effects::CallEffects::UNKNOWN, Function::call_effects)
    }

    /// The atom of the root's global lexical declaration `declaration` (`GlobalLexicalIndex`), which
    /// a record that reaches the binding by index names (`staged::global_lexical_access`).
    #[inline]
    pub fn global_lexical_atom(&self, declaration: u32) -> Option<Atom> {
        self.function_get(0)?
            .global_lexical_atoms()
            .get(declaration as usize)
            .copied()
    }

    #[cold]
    #[inline(never)]
    pub(super) fn recompile_function(&self, index: usize) -> &Function {
        let lowered = || {
            &**self.functions[index]
                .record
                .get_or_init(|| std::rc::Rc::new(self.built_record(index, RecordUse::Kept)))
        };
        self.tier0_record(index).unwrap_or_else(lowered)
    }

    #[quench_macros::test_visible]
    /// `write` applied to `index`'s record: the record itself when it is compiled, else one
    /// built for this call alone and dropped after it. Encoding a program reads every
    /// record once; compiling its released ones all again for that held them all at once
    /// (typescript.js: 21.7K functions, +38 MB at a cold compile's peak).
    pub(crate) fn with_record<R>(&self, index: usize, write: impl FnOnce(&Function) -> R) -> R {
        // A record running unlowered (`tier0`) is not the lowered one encoding reads.
        match self.functions[index].record.get() {
            Some(function) => write(function),
            None => write(&self.built_record(index, RecordUse::Transient)),
        }
    }

    /// `index`'s record, from its unlowered form, its encoded entry or its source; the host
    /// counts each as work (`set_record_built`).
    #[inline]
    pub(super) fn built_record(&self, index: usize, purpose: RecordUse) -> Function {
        let function = self.build_record(index, purpose);
        if let Some(action) = RECORD_BUILT.get() {
            action();
        }
        function
    }

    /// The record of a lazily lowered Wasm function, or `None` for a function that is not one.
    pub(super) fn wasm_lazy_record(&self, index: usize) -> Option<Function> {
        #[cfg(feature = "lane")]
        if let Some(lazy) = &self.wasm_lazy {
            let function = lazy.lower(index, &self.constants);
            function.decoded.prime_loop(&function.code, &function.wide);
            return Some(function);
        }
        #[cfg(not(feature = "lane"))]
        if self.wasm_lazy.is_some() {
            panic!(
                "native Wasm function {index} of {} was not lowered before linking",
                self.source_name
            );
        }
        None
    }

    pub(super) fn build_record(&self, index: usize, purpose: RecordUse) -> Function {
        let unlowered = self.take_unlowered(index, purpose);
        if let Some(unlowered) = unlowered {
            if !crate::DYNAMIC_EXECUTION_ENABLED {
                panic!(
                    "native function {index} of {} was not lowered before linking",
                    self.source_name
                );
            }
            let rewrites_pending = self.rewrite_ranges.defers(index);
            let function = self.lower_unlowered(index, unlowered, rewrites_pending);
            function.decoded.prime_loop(&function.code, &function.wide);
            return function;
        }
        // A Wasm module's function lowers from its bytes through the frontend, which a build
        // without `jit` does not carry: its images archive every record.
        if let Some(function) = self.wasm_lazy_record(index) {
            return function;
        }
        let deferred = self
            .encoded_records
            .as_deref()
            .and_then(|records| binary::decode_deferred_function(records, index));
        let function = match deferred {
            Some(decoded) => self.archived_record(index, decoded),
            None => self.recompile_record(index),
        };
        // As `ResidualProgram::prime_loop_decoding` primes an installed program's records.
        function.decoded.prime_loop(&function.code, &function.wide);
        function
    }

    /// The unlowered record `index` for a load of `purpose`, taken from its slot.
    pub(super) fn take_unlowered(&self, index: usize, purpose: RecordUse) -> Option<Function> {
        let header = self.functions[index].header();
        let slot = &self.functions[index].unlowered;
        match purpose {
            RecordUse::Kept => slot.take().map(|unlowered| unlowered.into_function(header)),
            RecordUse::Transient => {
                slot.with(|unlowered| unlowered.map(|unlowered| unlowered.function(header)))
            }
        }
    }

    /// The archived record `index`, decoded: lowered again when its load deferred lowering.
    pub(super) fn archived_record<E: std::fmt::Display>(
        &self,
        index: usize,
        decoded: Result<Function, E>,
    ) -> Function {
        let function = decoded.unwrap_or_else(|error| {
            panic!(
                "function {index} of {} does not decode: {error}",
                self.source_name
            )
        });
        let entry = self
            .encoded_records
            .as_deref()
            .and_then(|records| records.ranges.get(index).copied().flatten());
        let function = match entry {
            Some(record) if record.unlowered() => {
                self.lower_unlowered(index, function, record.rewrites_pending())
            }
            _ => function,
        };
        if let (Some(action), Some(bytes)) = (
            RECORD_READ.get(),
            self.encoded_records
                .as_deref()
                .and_then(|records| binary::deferred_record_bytes(records, index)),
        ) {
            action(bytes);
        }
        function
    }

    /// Function `index`'s encoded record where it is encoded unlowered: the form its first runs
    /// may execute (`tier0_record`). Its pending rewrites wait for its lowering, as a program
    /// run without specialization runs unrewritten code.
    pub(super) fn encoded_unlowered(&self, index: usize) -> Option<Function> {
        let records = self.encoded_records.as_deref()?;
        let entry = records.ranges.get(index).copied().flatten()?;
        entry.unlowered().then(|| binary::decode_deferred_function(records, index)?.ok())?
    }

    /// The interpreter can reconstruct a missing record from the retained source.
    pub(super) fn recompile_record(&self, index: usize) -> Function {
        #[cfg(not(feature = "lane"))]
        panic!(
            "native function {index} of {} has no archived record and this build compiles no source",
            self.source_name
        );
        #[cfg(feature = "lane")]
        {
            crate::compile::replay::recompile(self, index as u32)
                .unwrap_or_else(|error| {
                    panic!(
                        "function {index} of {} does not compile again: {error}",
                        self.source_name
                    )
                })
                .function
        }
    }

    /// An unlowered record lowered against the finished program's tables, as its load
    /// would have lowered it (`compile::lower_settled`), with its register roots. Where
    /// `rewrites_pending`, the record's rewrites run first, as the load deferred them
    /// (`compile::settle_deferred_rewrite`): the rewrites come before lowering, as the load's
    /// own order has them.
    #[cold]
    #[inline(never)]
    pub(super) fn lower_unlowered(
        &self,
        index: usize,
        mut function: Function,
        rewrites_pending: bool,
    ) -> Function {
        if rewrites_pending {
            crate::compile::settle_deferred_rewrite(self, index as u32, &mut function);
        }
        let solved = crate::compile::lower_settled(
            &mut function,
            &crate::compile::LoweringTables {
                object_sites: &self.object_sites,
                methods: self,
                field_sites: &self.field_sites,
                superinstructions: &self.superinstructions,
                specialized: self.specialized,
                undefined_constant: self.undefined_constant_index(),
            },
            |atom| self.atoms.get(atom),
            &mut crate::compile::CompileScratch::default(),
        );
        function.register_roots = crate::compile::liveness::register_roots_from(
            &function,
            self,
            &self.field_sites,
            &self.superinstructions,
            solved,
        );
        function.shrink_to_fit();
        function
    }

    /// The index of this program's `undefined` constant, found on first use.
    pub(super) fn undefined_constant_index(&self) -> u32 {
        *self.undefined_constant.get_or_init(|| {
            let index = self
                .constants
                .iter()
                .position(|constant| matches!(constant, Constant::Undefined))
                .expect("a program with an unlowered record holds the `undefined` constant");
            u32::try_from(index).expect("constant index fits u32")
        })
    }
}
