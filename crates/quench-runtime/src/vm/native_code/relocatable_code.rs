//! Machine code with relocations: a function compiled with every run-time address a symbol,
//! linked by patching. Ahead-of-time images (`aot_image`) and lane regions
//! (`compiled::lane_region::relocs`) both link through `apply_relocation`.

/// AArch64 `b imm26`: the 26-bit word offset of a branch, which `arm64_call_reaches` checks
/// (the patch itself is `quench_bjit::patch::patch_branch`).
pub(in crate::vm) const ARM64_BRANCH_IMMEDIATE_BITS: u32 = 26;
pub(in crate::vm) const ARM64_INSTRUCTION_BYTES: usize = 4;
const ARM64_INSTRUCTION_ALIGNMENT_BITS: u32 = 2;

/// AArch64 page size, and the immediate fields of `adrp` (a 21-bit signed page count
/// split into `immlo`/`immhi`) and `add` (an unsigned 12-bit offset within the page).
const ARM64_PAGE_BITS: u32 = 12;
const ARM64_PAGE_MASK: u64 = (1 << ARM64_PAGE_BITS) - 1;
const ARM64_ADRP_IMM_BITS: u32 = 21;
const ARM64_ADRP_IMMLO_SHIFT: u32 = 29;
const ARM64_ADRP_IMMHI_SHIFT: u32 = 5;
const ARM64_ADRP_IMMHI_BITS: u32 = 19;
/// The low bits of an ADRP page offset, which go in `immlo`; `immhi` takes the rest.
const ARM64_ADRP_IMMLO_BITS: u32 = 2;
/// The `adrp` bits that are not its immediate: the opcode and the destination register.
const ARM64_ADRP_FIXED_MASK: u32 = 0x9F00_001F;
const ARM64_ADD_IMM12_SHIFT: u32 = 10;
const ARM64_ADD_IMM12_MASK: u32 = 0xFFF << ARM64_ADD_IMM12_SHIFT;
/// `add xN, xN, #imm12` with no shift: the only form a page offset links into here.
const ARM64_ADD_OPCODE_MASK: u32 = 0x7F00_0000;
const ARM64_ADD_OPCODE: u32 = 0x1100_0000;

/// A relocation kind an image can patch: the kinds `apply_relocation` fills, in the order an image
/// file numbers them (`PATCHABLE`), so a new kind is appended. The code generator maps its own
/// relocation kinds onto these (`quench-compiled`, `jit_backend::relocatable_code`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RelocKind {
    Abs8,
    X86PCRel4,
    X86CallPCRel4,
    X86CallPLTRel4,
    Arm64Call,
    Aarch64AdrPrelPgHi21,
    Aarch64AddAbsLo12Nc,
    Abs4,
}

/// The relocation kinds `apply_relocation` fills, in the order an image file numbers them.
pub const PATCHABLE: [RelocKind; 8] = [
    RelocKind::Abs8,
    RelocKind::X86PCRel4,
    RelocKind::X86CallPCRel4,
    RelocKind::X86CallPLTRel4,
    RelocKind::Arm64Call,
    RelocKind::Aarch64AdrPrelPgHi21,
    RelocKind::Aarch64AddAbsLo12Nc,
    RelocKind::Abs4,
];

/// One relocation of compiled code: the field at `offset` takes the address of symbol
/// `(namespace, key)` plus `addend`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relocation {
    pub offset: usize,
    pub kind: RelocKind,
    pub namespace: u32,
    pub key: u32,
    pub addend: i64,
}

/// Position-independent machine code and the relocations that link it.
#[derive(Debug)]
pub struct RelocatableCode {
    pub code: Box<[u8]>,
    pub relocations: Box<[Relocation]>,
}

impl RelocatableCode {
    /// The code patched for `address`, each symbol resolved by `resolve`; an error names the
    /// first symbol it cannot resolve or relocation it cannot fill.
    pub fn link(
        &self,
        address: u64,
        resolve: impl FnMut(u32, u32) -> Option<u64>,
    ) -> Result<Vec<u8>, String> {
        self.link_through(address, resolve, |target| target)
    }

    /// `link`, where an `Arm64Call` the branch cannot reach is re-pointed at `veneer(target)`, a
    /// stub beside the code that reaches it (a 16-byte local veneer). A target in range keeps its
    /// direct branch.
    pub fn link_through(
        &self,
        address: u64,
        mut resolve: impl FnMut(u32, u32) -> Option<u64>,
        mut veneer: impl FnMut(u64) -> u64,
    ) -> Result<Vec<u8>, String> {
        let mut linked = self.code.to_vec();
        for relocation in &*self.relocations {
            let mut value = resolve(relocation.namespace, relocation.key).ok_or_else(|| {
                format!(
                    "unresolved symbol ({}, {})",
                    relocation.namespace, relocation.key
                )
            })?;
            // A branch into a code heap the loader placed away from the target takes its stub.
            let target = value.wrapping_add(relocation.addend as u64);
            if relocation.kind == RelocKind::Arm64Call
                && !arm64_call_reaches(address + relocation.offset as u64, target)
            {
                value = veneer(target).wrapping_sub(relocation.addend as u64);
            }
            apply_relocation(
                &mut linked,
                address,
                (relocation.offset, relocation.kind, relocation.addend),
                value,
            )
            .map_err(|error| {
                format!(
                    "symbol ({}, {}) at {value:#x} (relocation {:#x} of {:#x}): {error}",
                    relocation.namespace, relocation.key, relocation.offset, address
                )
            })?;
        }
        Ok(linked)
    }
}

/// Whether an `Arm64Call` at `from` reaches `to` directly: an aligned displacement inside the
/// branch's signed immediate, which a 16-byte veneer stands in for beyond it.
pub(crate) fn arm64_call_reaches(from: u64, to: u64) -> bool {
    let delta = to as i64 - from as i64;
    let words = delta >> ARM64_INSTRUCTION_ALIGNMENT_BITS;
    let limit = 1_i64 << (ARM64_BRANCH_IMMEDIATE_BITS - 1);
    delta & ((1 << ARM64_INSTRUCTION_ALIGNMENT_BITS) - 1) == 0 && (-limit..limit).contains(&words)
}

/// Fills the field at `offset` of `code`, which will run at `address`, with `value` as
/// relocation `kind` with `addend` says.
pub(in crate::vm) fn apply_relocation(
    code: &mut [u8],
    address: u64,
    (offset, kind, addend): (usize, RelocKind, i64),
    value: u64,
) -> Result<(), String> {
    let site = address
        .checked_add(offset as u64)
        .ok_or("relocation address overflow")?;
    let relative = || displacement(value, addend, site);
    let bytes = code
        .get_mut(offset..)
        .ok_or("relocation is outside its code")?;
    let target = value.wrapping_add(addend as u64);
    match kind {
        RelocKind::Abs8 => write_field(bytes, &target.to_le_bytes()),
        RelocKind::Abs4 => write_field(
            bytes,
            &u32::try_from(target)
                .map_err(|_| "relocation is out of 32-bit range")?
                .to_le_bytes(),
        ),
        RelocKind::X86PCRel4 | RelocKind::X86CallPCRel4 | RelocKind::X86CallPLTRel4 => write_field(
            bytes,
            &i32::try_from(relative()?)
                .map_err(|_| "relocation is out of rel32 range")?
                .to_le_bytes(),
        ),
        RelocKind::Arm64Call => patch_arm64_call(bytes, relative),
        RelocKind::Aarch64AdrPrelPgHi21 => patch_arm64_adrp(bytes, target, site),
        RelocKind::Aarch64AddAbsLo12Nc => patch_arm64_add_low12(bytes, target),
    }
}

/// The displacement from `site` to `value` plus `addend`, the value a PC-relative field holds.
fn displacement(value: u64, addend: i64, site: u64) -> Result<i64, String> {
    (value as i64)
        .checked_add(addend)
        .and_then(|target| target.checked_sub(site as i64))
        .ok_or_else(|| "relocation displacement overflow".to_owned())
}

/// Overwrites the start of `bytes`, the field a relocation fills, with `word`.
fn write_field(bytes: &mut [u8], word: &[u8]) -> Result<(), String> {
    bytes
        .get_mut(..word.len())
        .ok_or("relocation is outside its code")?
        .copy_from_slice(word);
    Ok(())
}

/// Patches the `bl` at the start of `bytes` to branch `relative()` bytes on, as the stencils' branches are
/// (`quench_bjit::patch::patch_branch`).
fn patch_arm64_call(
    bytes: &mut [u8],
    relative: impl FnOnce() -> Result<i64, String>,
) -> Result<(), String> {
    let field = bytes
        .get_mut(..quench_bjit::patch::INSN_BYTES)
        .ok_or("relocation is outside its code")?;
    let word = u32::from_le_bytes((&*field).try_into().expect("four-byte instruction"));
    let patched = quench_bjit::patch::patch_branch(word, quench_bjit::BRANCH26, relative()?)
        .map_err(|_| "relocation is out of branch range")?;
    field.copy_from_slice(&patched.to_le_bytes());
    Ok(())
}

/// Patches the `adrp` at the start of `bytes` to address the page of `target` from the page of `site`.
fn patch_arm64_adrp(bytes: &mut [u8], target: u64, site: u64) -> Result<(), String> {
    let page = |address: u64| (address >> ARM64_PAGE_BITS) as i64;
    let imm = page(target).wrapping_sub(page(site));
    let limit = 1_i64 << (ARM64_ADRP_IMM_BITS - 1);
    if !(-limit..limit).contains(&imm) {
        return Err("relocation is out of page range".into());
    }
    let field = bytes
        .get_mut(..ARM64_INSTRUCTION_BYTES)
        .ok_or("relocation is outside its code")?;
    let word = u32::from_le_bytes((&*field).try_into().expect("four-byte instruction"));
    let immlo = (imm as u32 & ((1 << ARM64_ADRP_IMMLO_BITS) - 1)) << ARM64_ADRP_IMMLO_SHIFT;
    let immhi = ((imm as u32 >> ARM64_ADRP_IMMLO_BITS) & ((1 << ARM64_ADRP_IMMHI_BITS) - 1))
        << ARM64_ADRP_IMMHI_SHIFT;
    field.copy_from_slice(&((word & ARM64_ADRP_FIXED_MASK) | immlo | immhi).to_le_bytes());
    Ok(())
}

/// Patches the `add` at the start of `bytes` with the page offset of `target`.
fn patch_arm64_add_low12(bytes: &mut [u8], target: u64) -> Result<(), String> {
    let field = bytes
        .get_mut(..ARM64_INSTRUCTION_BYTES)
        .ok_or("relocation is outside its code")?;
    let word = u32::from_le_bytes((&*field).try_into().expect("four-byte instruction"));
    if word & ARM64_ADD_OPCODE_MASK != ARM64_ADD_OPCODE {
        return Err("a page-offset relocation fills an add immediate".into());
    }
    let imm12 = (target & ARM64_PAGE_MASK) as u32;
    field.copy_from_slice(
        &((word & !ARM64_ADD_IMM12_MASK) | (imm12 << ARM64_ADD_IMM12_SHIFT)).to_le_bytes(),
    );
    Ok(())
}
