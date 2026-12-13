use super::*;

/// The entry table (`crate::native_program::LinkedTable` reads it): the ABI header word; one
/// entry per function, each the address of its entry definition (`first` plus the ID); one base body
/// address per function (`bases`, by declaration); then the image file's address and length, the
/// call records' address, the helper record's address and count, and the RegExp record's address and count.
pub(super) fn entry_table(
    isa: &dyn TargetIsa,
    namespace: &str,
    (bases, first): (&[u32], u32),
    (file_length, regexps): (usize, usize),
) -> Result<NativeData, String> {
    let pointer_bytes = usize::from(isa.pointer_bytes());
    if pointer_bytes != std::mem::size_of::<usize>() {
        return Err("native image pointer width differs from host".into());
    }
    let header = quench_runtime::NATIVE_JS_IMAGE_HEADER_WORDS;
    let count = bases.len();
    let addresses = entry_function_addresses(bases, first, pointer_bytes)?;
    let tail = header + ENTRY_WORDS_PER_FUNCTION * count;
    let data_addresses = entry_data_addresses(tail, pointer_bytes)?;
    let bytes = entry_tail_bytes(tail, pointer_bytes, file_length, regexps);
    Ok(NativeData {
        name: format!("{namespace}_entries"),
        bytes,
        alignment: pointer_bytes as u64,
        writable: false,
        function_addresses: addresses,
        data_addresses,
    })
}

/// The byte offset of word `word` of the entry table, which must fit a relocation offset.
fn entry_offset(word: usize, pointer_bytes: usize) -> Result<u32, &'static str> {
    u32::try_from(word * pointer_bytes).map_err(|_| "native entry table exceeds relocation offsets")
}

/// The function addresses of the entry table: the ABI declaration, then each function's entry
/// and base body, in function order.
fn entry_function_addresses(
    bases: &[u32],
    first: u32,
    pointer_bytes: usize,
) -> Result<Vec<NativeFunctionAddress>, String> {
    let header = quench_runtime::NATIVE_JS_IMAGE_HEADER_WORDS;
    let count = bases.len();
    let mut addresses = vec![NativeFunctionAddress {
        offset: 0,
        function: ABI_DECLARATION,
    }];
    for (id, &base) in bases.iter().enumerate() {
        addresses.push(NativeFunctionAddress {
            offset: entry_offset(header + id, pointer_bytes)?,
            function: first + id as u32,
        });
        addresses.push(NativeFunctionAddress {
            offset: entry_offset(header + count + id, pointer_bytes)?,
            function: base,
        });
    }
    Ok(addresses)
}

/// The data addresses of the entry table's tail: the image record and the call records, helpers
/// and regexps records.
fn entry_data_addresses(
    tail: usize,
    pointer_bytes: usize,
) -> Result<Vec<NativeDataAddress>, String> {
    Ok(vec![
        NativeDataAddress {
            offset: entry_offset(tail, pointer_bytes)?,
            data: IMAGE_RECORD,
            addend: 0,
        },
        NativeDataAddress {
            offset: entry_offset(tail + TAIL_CALL_RECORDS, pointer_bytes)?,
            data: CALL_RECORDS_RECORD,
            addend: 0,
        },
        NativeDataAddress {
            offset: entry_offset(tail + TAIL_HELPERS, pointer_bytes)?,
            data: HELPERS_RECORD,
            addend: 0,
        },
        NativeDataAddress {
            offset: entry_offset(tail + TAIL_REGEXPS, pointer_bytes)?,
            data: REGEXPS_RECORD,
            addend: 0,
        },
    ])
}

/// The bytes of the entry table's tail: the regexp count, file length and helper count words.
fn entry_tail_bytes(
    tail: usize,
    pointer_bytes: usize,
    file_length: usize,
    regexps: usize,
) -> Vec<u8> {
    let mut bytes = vec![0; (tail + TAIL_WORDS) * pointer_bytes];
    bytes[(tail + TAIL_REGEXPS_COUNT) * pointer_bytes..(tail + TAIL_WORDS) * pointer_bytes]
        .copy_from_slice(&regexps.to_ne_bytes());
    bytes[(tail + TAIL_FILE_LENGTH) * pointer_bytes..(tail + TAIL_CALL_RECORDS) * pointer_bytes]
        .copy_from_slice(&file_length.to_ne_bytes());
    bytes[(tail + TAIL_HELPERS_COUNT) * pointer_bytes..(tail + TAIL_REGEXPS) * pointer_bytes]
        .copy_from_slice(&crate::compiled::LaneHelper::COUNT.to_ne_bytes());
    bytes
}
