//! Bytecode tests: runtime abi checks.

use super::*;

#[test]
fn decoder_rejects_runtime_abi_mismatch_before_tables() {
    let program =
        one_function_program(vec![Instr::new(Op::Return, 0, 0, 0, 0)], Default::default());
    let path = std::env::temp_dir().join(format!("quench-invalid-abi-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    let abi_bytes = ResidualProgram::RUNTIME_ABI_FINGERPRINT.to_le_bytes();
    let abi_offset = bytes
        .windows(abi_bytes.len())
        .position(|window| window == abi_bytes)
        .expect("serialized residual contains its runtime ABI fingerprint");
    bytes[abi_offset] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    let result = ResidualProgram::read_binary(&path);
    std::fs::remove_file(path).unwrap();
    assert_eq!(result.unwrap_err(), "residual runtime ABI mismatch");
}

#[test]
fn decoder_rejects_runtime_abi_without_derived_fact_layout() {
    let program =
        crate::Engine::specialize("function check() { return 42; } check();", "fact-layout.js")
            .unwrap();
    let path = std::env::temp_dir().join(format!("quench-legacy-fact-abi-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    let fingerprint = ResidualProgram::RUNTIME_ABI_FINGERPRINT;
    let abi = fingerprint.to_le_bytes();
    let offset = bytes
        .windows(abi.len())
        .position(|window| window == abi)
        .unwrap();
    // The previous signature omitted both one-byte derived-layout widths.
    const LEGACY_LAYOUT_MASK: u64 = u16::MAX as u64;
    let legacy = (fingerprint & !LEGACY_LAYOUT_MASK).to_le_bytes();
    bytes[offset..offset + legacy.len()].copy_from_slice(&legacy);
    std::fs::write(&path, bytes).unwrap();
    let result = ResidualProgram::read_binary(&path);
    std::fs::remove_file(path).unwrap();
    assert_eq!(result.unwrap_err(), "residual runtime ABI mismatch");
}
