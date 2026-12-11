//! The records a strict or residual image's code addresses (`Data`): read-only bytes and tables, each once, the
//! writable cells of a closed program's static storage in one record, the collector's root table and the site table,
//! and the global value each use's address comes from.
use quench_layers::engine::closed_code::frontend::FunctionBuilder;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_layers::engine::{
    NATIVE_DATA_NAMESPACE, NativeData, NativeDataAddress, NativeFunctionAddress,
};
use std::collections::BTreeMap;

/// The bytes the entry names, each once.
#[derive(Default)]
pub(crate) struct Data {
    pub(crate) records: Vec<NativeData>,
    /// Ordered, not hashed: a hashed map's probe count follows the process's random seed, which moved the
    /// residual compile by a few Ir from run to run and flipped the gate's tier order.
    index: BTreeMap<Vec<u8>, u32>,
    /// The offset in the cell record (`cell_record`) of each key the entry names (`cell`), each once: a dense id (a
    /// function index).
    cells: Vec<Option<u32>>,
    /// The one writable record every cell lies in, so the collector's roots are one range (`finish_roots`).
    cell_record: Option<u32>,
    /// The record the image's site table fills (`sites`), once its functions are compiled.
    pub(crate) sites: Option<u32>,
    /// The record of the image's root table (`roots`), which `finish_roots` fills once every cell is named.
    roots: Option<u32>,
    /// The global value of each record in the function `symbols_of` names (`symbol`): one per record and
    /// function, so each use's address is the same instruction, which the optimizer merges.
    symbols: Vec<Option<ir::GlobalValue>>,
    /// The global value of each cell (`cell_symbol`) in the same function, by its key.
    cell_symbols: Vec<Option<ir::GlobalValue>>,
    symbols_of: Option<ir::UserFuncName>,
    /// The record of each dispatch table (`table`), by its functions, each once.
    tables: BTreeMap<Vec<u32>, u32>,
}

impl Data {
    /// The address of `bytes` in the entry `builder` emits.
    pub(crate) fn address(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        bytes: Vec<u8>,
        pointer: ir::Type,
    ) -> ir::Value {
        self.aligned(builder, bytes, 1, pointer)
    }

    /// The address of `bytes` read as words (word-aligned): a value every evaluation of its literal shares.
    pub(crate) fn words(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        bytes: Vec<u8>,
        pointer: ir::Type,
    ) -> ir::Value {
        self.aligned(builder, bytes, u64::from(pointer.bytes()), pointer)
    }

    /// The address of read-only `bytes` at `alignment` at least, one record per distinct bytes over the whole entry.
    pub(crate) fn aligned(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        bytes: Vec<u8>,
        alignment: u64,
        pointer: ir::Type,
    ) -> ir::Value {
        let records = &mut self.records;
        let index = *self.index.entry(bytes).or_insert_with_key(|bytes| {
            records.push(NativeData {
                name: format!("quench_strict_bytes_{}", records.len()),
                // An empty record still has an address: a byte no call reads.
                bytes: if bytes.is_empty() {
                    vec![0]
                } else {
                    bytes.clone()
                },
                alignment,
                writable: false,
                function_addresses: Vec::new(),
                data_addresses: Vec::new(),
            });
            (records.len() - 1) as u32
        });
        if let Some(record) = self.records.get_mut(index as usize) {
            record.alignment = record.alignment.max(alignment);
        }
        self.symbol(builder, index, pointer)
    }

    /// The address of a read-only table of the addresses of `functions` (module function indices), one word each,
    /// one record per distinct table over the whole entry.
    pub(crate) fn table(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        functions: Vec<u32>,
        pointer: ir::Type,
    ) -> ir::Value {
        let records = &mut self.records;
        let word = pointer.bytes() as usize;
        let index = *self
            .tables
            .entry(functions)
            .or_insert_with_key(|functions| {
                let function_addresses = functions
                    .iter()
                    .enumerate()
                    .map(|(at, function)| NativeFunctionAddress {
                        offset: (at * word) as u32,
                        function: *function,
                    })
                    .collect();
                records.push(NativeData {
                    name: format!("quench_strict_table_{}", records.len()),
                    bytes: vec![0; functions.len().max(1) * word],
                    alignment: word as u64,
                    writable: false,
                    function_addresses,
                    data_addresses: Vec::new(),
                });
                (records.len() - 1) as u32
            });
        self.symbol(builder, index, pointer)
    }

    /// The address of writable cell `key` of `bytes` zero bytes (word-aligned), one cell per key over the whole entry:
    /// a closed program's static storage, as a closure's own fields. Every cell lies in one record (`cell_record`).
    pub(crate) fn cell(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        key: u32,
        bytes: usize,
        pointer: ir::Type,
    ) -> ir::Value {
        let word = std::mem::size_of::<u64>();
        let records = &mut self.records;
        let record = *self.cell_record.get_or_insert_with(|| {
            records.push(NativeData {
                name: "quench_residual_cells".to_owned(),
                bytes: Vec::new(),
                alignment: word as u64,
                writable: true,
                function_addresses: Vec::new(),
                data_addresses: Vec::new(),
            });
            (records.len() - 1) as u32
        });
        if self.cells.len() <= key as usize {
            self.cells.resize(key as usize + 1, None)
        }
        let cells = &mut self.records[record as usize].bytes;
        let offset = *self.cells[key as usize].get_or_insert_with(|| {
            let offset = cells.len();
            cells.resize(offset + bytes.max(1).next_multiple_of(word), 0);
            offset as u32
        });
        self.cell_symbol(builder, (record, key, offset), pointer)
    }

    /// The address of the image's root table: a count, then each writable record's start and end
    /// (`collector::quench_heap_start`), which `finish_roots` fills once the entry's functions name every cell.
    pub(crate) fn roots(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        pointer: ir::Type,
    ) -> ir::Value {
        let records = &mut self.records;
        let index = *self.roots.get_or_insert_with(|| {
            records.push(NativeData {
                name: "quench_residual_roots".to_owned(),
                bytes: Vec::new(),
                alignment: std::mem::size_of::<u64>() as u64,
                writable: false,
                function_addresses: Vec::new(),
                data_addresses: Vec::new(),
            });
            (records.len() - 1) as u32
        });
        self.symbol(builder, index, pointer)
    }

    /// Fills the root table (`roots`) with every writable record's start and end.
    pub(crate) fn finish_roots(&mut self) {
        /// Words of a range in the root table: its start and end.
        const RANGE_WORDS: usize = 2;
        let Some(table) = self.roots else { return };
        let word = std::mem::size_of::<u64>();
        let cells: Vec<(u32, usize)> = self
            .records
            .iter()
            .enumerate()
            .filter(|(_, record)| record.writable)
            .map(|(index, record)| (index as u32, record.bytes.len()))
            .collect();
        let mut bytes = vec![0; word * (1 + RANGE_WORDS * cells.len())];
        bytes[..word].copy_from_slice(&(cells.len() as u64).to_ne_bytes());
        let mut addresses = Vec::new();
        for (at, (data, length)) in cells.into_iter().enumerate() {
            let offset = (word * (1 + RANGE_WORDS * at)) as u32;
            addresses.push(NativeDataAddress {
                offset,
                data,
                addend: 0,
            });
            addresses.push(NativeDataAddress {
                offset: offset + word as u32,
                data,
                addend: length as i64,
            });
        }
        if let Some(record) = self.records.get_mut(table as usize) {
            record.bytes = bytes;
            record.data_addresses = addresses;
        }
    }

    /// The address of the image's site table (`jit_backend::code_sites`), a record the link fills once every function
    /// is compiled: one per image.
    pub(crate) fn sites(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        pointer: ir::Type,
    ) -> ir::Value {
        let records = &mut self.records;
        let index = *self.sites.get_or_insert_with(|| {
            records.push(NativeData {
                name: "quench_residual_sites".to_owned(),
                bytes: vec![0; quench_runtime::vm::jit_backend::site_layout::HEADER_BYTES],
                alignment: std::mem::size_of::<u64>() as u64,
                writable: false,
                function_addresses: Vec::new(),
                data_addresses: Vec::new(),
            });
            (records.len() - 1) as u32
        });
        self.symbol(builder, index, pointer)
    }

    /// The address of data record `index` in the function `builder` emits. The record's global value
    /// is declared once per function, so repeated uses name the same address.
    /// Forgets the symbols declared in the function being built, which an aborted attempt declared in a function that
    /// is thrown away: the retry, of the same name, declares its own.
    pub(crate) fn forget_symbols(&mut self) {
        self.symbols_of = None;
        self.symbols.clear();
        self.cell_symbols.clear();
    }

    fn symbol(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        index: u32,
        pointer: ir::Type,
    ) -> ir::Value {
        self.forget_other_function(builder);
        let at = index as usize;
        if self.symbols.len() <= at {
            self.symbols.resize(at + 1, None);
        }
        let symbol = match self.symbols[at] {
            Some(symbol) => symbol,
            None => *self.symbols[at].insert(declare_symbol(builder, index, 0)),
        };
        code::data_address(builder, pointer, symbol)
    }

    /// The address of cell `key` at `offset` in the cell record `record`: one symbol plus its offset, a single
    /// address instruction at each use (`symbol`).
    fn cell_symbol(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        (record, key, offset): (u32, u32, u32),
        pointer: ir::Type,
    ) -> ir::Value {
        self.forget_other_function(builder);
        let at = key as usize;
        if self.cell_symbols.len() <= at {
            self.cell_symbols.resize(at + 1, None);
        }
        let symbol = match self.cell_symbols[at] {
            Some(symbol) => symbol,
            None => {
                *self.cell_symbols[at].insert(declare_symbol(builder, record, i64::from(offset)))
            }
        };
        code::data_address(builder, pointer, symbol)
    }

    /// Clears the symbols declared in a function other than the one `builder` builds.
    fn forget_other_function(&mut self, builder: &FunctionBuilder<'_>) {
        if self.symbols_of.as_ref() != Some(&builder.func.name) {
            self.forget_symbols();
            self.symbols_of = Some(builder.func.name.clone());
        }
    }
}

/// A global value in the function `builder` builds for data record `index`, `offset` bytes past its start.
fn declare_symbol(builder: &mut FunctionBuilder<'_>, index: u32, offset: i64) -> ir::GlobalValue {
    let name = builder
        .func
        .declare_imported_user_function(ir::UserExternalName::new(NATIVE_DATA_NAMESPACE, index));
    builder.create_global_value(ir::GlobalValueData::Symbol {
        name: ir::ExternalName::user(name),
        offset: ir::Imm64::new(offset),
        colocated: true,
        tls: false,
    })
}
