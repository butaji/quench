//! The cells a module's imports link to: each import slot of a set of files, resolved to the exporter
//! slot that holds its binding, the way the runtime linker resolves it (`resolve_static_module_export`
//! in `vm/module_graph/static_exports.rs`). A re-exported name is followed through its request to the
//! file that defines it, and a star re-export answers a name only when its candidates agree.
//!
//! `LinkedFile::of` reads a compiled module's imports, local exports and re-exports from its
//! `ResidualProgram`. A local's slot is its first index in the root function's `local_atoms`, as the
//! runtime's `local_slots` takes it (`vm/module_graph.rs`). A namespace object, a source-phase,
//! deferred or typed import, and a name no file provides are `LinkGap`s, never a guessed cell.

use super::abstract_frame::Slot;
use super::abstract_stage::AbstractValue;
use crate::bytecode::{
    ModuleImportBinding, ModuleImportName, ModuleLinkPlan, ModuleReexport, ModuleRequestPhase,
    ResidualProgram,
};
use crate::typed_ir::Type;

/// One file's linking inputs. `requests[i]` is the index of the file that request `i` names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkedFile {
    pub requests: Vec<u32>,
    pub imports: Vec<LinkedImport>,
    /// The local exports: an exported name and the slot that holds its binding.
    pub exports: Vec<(String, u16)>,
    pub reexports: Vec<LinkedReexport>,
}

/// An import binding: the slot it writes, the request it names and what it imports from there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedImport {
    pub slot: u16,
    pub request: u32,
    pub imported: ImportedName,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportedName {
    Named(String),
    Namespace,
    /// A source-phase, deferred or typed import: its value is not an exporter's binding.
    Unbound,
}

/// A re-export: a name taken from a request, a namespace, or every name of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkedReexport {
    Named {
        request: u32,
        imported: String,
        exported: String,
    },
    Namespace {
        exported: String,
    },
    Star {
        request: u32,
    },
}

impl LinkedReexport {
    /// The name this re-export exports, or `None` for a star, which exports the names of its request.
    fn exported(&self) -> Option<&str> {
        match self {
            Self::Named { exported, .. } | Self::Namespace { exported } => Some(exported),
            Self::Star { .. } => None,
        }
    }
}

/// Why the imports of a set of files cannot all be linked to exporter cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkGap {
    /// `import * as`: a namespace object, which is no exporter's cell.
    NamespaceImport { file: u32, slot: u16 },
    /// A source-phase, deferred or typed import: a module source or namespace, not a cell.
    UnlinkedImport { file: u32, slot: u16 },
    /// `export * as name from`: a namespace object, which is no exporter's cell.
    NamespaceReexport { file: u32, exported: String },
    /// A name that `file` does not export, directly, through a re-export or through a star.
    MissingExport { file: u32, name: String },
    /// A name that the star re-exports of `file` bind to different cells.
    AmbiguousExport { file: u32, name: String },
    /// Request `request` of `file` names no file of the list.
    UnresolvedRequest { file: u32, request: u32 },
    /// A file index that no file of the list has.
    UnknownFile { file: u32 },
    /// A specifier that the program's module requests do not list.
    UnknownRequest { source: String },
    /// A local that the module body's root function holds no slot for.
    UnknownLocal { local: String },
}

/// A module-environment slot the entry body starts with. The solve binds `value` to the slot before
/// the body's first row; `stored` marks it initialized on every path, so no read sees its start. `function`, where
/// the slot imports a closure of one exporter function, names that function (`ExportedFunction`) and its file: the
/// solve binds the slot to a function of its own instead of `value`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModuleSeed {
    pub slot: u16,
    pub value: Slot,
    pub stored: bool,
    pub function: Option<(u32, ExportedFunction)>,
}

/// The function a module cell holds, when the cell holds exactly one closure site: the function, and what a call of it
/// returns (`returned`, with the exporter's sites and program proofs stripped, as `transfer` strips them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportedFunction {
    pub function: u32,
    pub returned: Slot,
}

/// One module cell of a solved file that another file imports: its final value (every store to it, the stores of the
/// closures released at the body's end included), whether every normal exit of the body stores it, and the function
/// it holds, if any.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportedCell {
    pub slot: u16,
    pub value: Slot,
    pub stored: bool,
    pub function: Option<ExportedFunction>,
}

/// The exported cells of one solved file. A file that exports no cell has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportedCells {
    pub cells: Vec<ExportedCell>,
}

impl ExportedCells {
    fn cell(&self, slot: u16) -> Option<ExportedCell> {
        self.cells.iter().find(|cell| cell.slot == slot).copied()
    }
}

/// The seeds of the import slots of `importer`, the file at index `file`. Each import reads its exporter's cell as
/// the exporter's solve left it. `exporters[i]` holds file `i`'s cells, so an exporter not yet solved, or the file
/// itself, seeds its import ANY and uninitialized. The caller holds the initialization order.
pub fn seeds_from(
    importer: &LinkedFile,
    file: u32,
    links: &ModuleLinks,
    exporters: &[ExportedCells],
) -> Vec<ModuleSeed> {
    importer
        .imports
        .iter()
        .map(|import| {
            let (exporter, slot) = links.cell(file, import.slot);
            let cell = exporters
                .get(exporter as usize)
                .and_then(|cells| cells.cell(slot));
            match cell {
                Some(cell) => ModuleSeed {
                    slot: import.slot,
                    value: transfer(cell.value),
                    stored: cell.stored,
                    function: cell.function.map(|function| (exporter, function)),
                },
                None => ModuleSeed {
                    slot: import.slot,
                    value: Slot::ANY,
                    stored: false,
                    function: None,
                },
            }
        })
        .collect()
}

/// The value of another solve's store, as this solve holds it: its type. The word and the records it names index
/// the other solve's own sites and string pool, and a function body or shape index is the other program's, so only
/// the language types carry over.
pub fn transfer(value: Slot) -> Slot {
    if value.ty == Type::NEVER {
        return Slot::UNSET;
    }
    Slot {
        value: AbstractValue::TOP,
        ty: value.ty.without_program_proof(),
    }
}

/// The exporter cell of every import slot of a set of files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleLinks {
    cells: rustc_hash::FxHashMap<(u32, u16), (u32, u16)>,
}

/// What a name resolves to from a file: an exporter's (file, slot), no binding, or conflicting cells.
enum Resolution {
    Cell(u32, u16),
    Missing,
    Ambiguous,
}

type Seen = rustc_hash::FxHashSet<(u32, String)>;

impl ModuleLinks {
    /// Resolves every import of `files`. The first import with no cell is the error.
    pub fn of(files: &[LinkedFile]) -> Result<Self, LinkGap> {
        let mut cells = rustc_hash::FxHashMap::default();
        for (file, linked) in (0u32..).zip(files) {
            for import in &linked.imports {
                let cell = import_cell(files, file, import)?;
                cells.insert((file, import.slot), cell);
            }
        }
        Ok(Self { cells })
    }

    /// The canonical (exporter file, exporter slot) of `slot` in `file`: the exporter's cell for an
    /// import slot, and the slot itself for any other.
    pub fn cell(&self, file: u32, slot: u16) -> (u32, u16) {
        self.cells.get(&(file, slot)).copied().unwrap_or((file, slot))
    }
}

fn import_cell(
    files: &[LinkedFile],
    file: u32,
    import: &LinkedImport,
) -> Result<(u32, u16), LinkGap> {
    let name = match &import.imported {
        ImportedName::Named(name) => name,
        ImportedName::Namespace => {
            return Err(LinkGap::NamespaceImport {
                file,
                slot: import.slot,
            });
        }
        ImportedName::Unbound => {
            return Err(LinkGap::UnlinkedImport {
                file,
                slot: import.slot,
            });
        }
    };
    let target = request_target(files, file, import.request)?;
    match resolve(files, target, name, &mut Seen::default())? {
        Resolution::Cell(exporter, slot) => Ok((exporter, slot)),
        Resolution::Missing => Err(LinkGap::MissingExport {
            file: target,
            name: name.clone(),
        }),
        Resolution::Ambiguous => Err(LinkGap::AmbiguousExport {
            file: target,
            name: name.clone(),
        }),
    }
}

/// ResolveExport: a local export, else the named or namespace re-export of the name, else the star
/// re-exports. A name already being resolved from `file` is `Missing`: a cycle binds nothing.
fn resolve(
    files: &[LinkedFile],
    file: u32,
    name: &str,
    seen: &mut Seen,
) -> Result<Resolution, LinkGap> {
    if !seen.insert((file, name.to_owned())) {
        return Ok(Resolution::Missing);
    }
    let linked = file_at(files, file)?;
    if let Some((_, slot)) = linked.exports.iter().find(|(exported, _)| exported == name) {
        return Ok(Resolution::Cell(file, *slot));
    }
    let reexport = linked
        .reexports
        .iter()
        .find(|reexport| reexport.exported() == Some(name));
    match reexport {
        Some(LinkedReexport::Named {
            request, imported, ..
        }) => {
            let target = request_target(files, file, *request)?;
            resolve(files, target, imported, seen)
        }
        Some(LinkedReexport::Namespace { exported }) => Err(LinkGap::NamespaceReexport {
            file,
            exported: exported.clone(),
        }),
        Some(LinkedReexport::Star { .. }) | None => resolve_star(files, file, name, seen),
    }
}

/// The star re-exports of `file` that bind `name`: they agree on one cell, or the name is ambiguous.
/// `default` is never exported by a star.
fn resolve_star(
    files: &[LinkedFile],
    file: u32,
    name: &str,
    seen: &mut Seen,
) -> Result<Resolution, LinkGap> {
    if name == "default" {
        return Ok(Resolution::Missing);
    }
    let mut found: Option<(u32, u16)> = None;
    for reexport in &file_at(files, file)?.reexports {
        let LinkedReexport::Star { request } = reexport else {
            continue;
        };
        let target = request_target(files, file, *request)?;
        match resolve(files, target, name, &mut seen.clone())? {
            Resolution::Missing => {}
            Resolution::Ambiguous => return Ok(Resolution::Ambiguous),
            Resolution::Cell(exporter, slot) => match found {
                Some(cell) if cell != (exporter, slot) => return Ok(Resolution::Ambiguous),
                _ => found = Some((exporter, slot)),
            },
        }
    }
    Ok(found.map_or(Resolution::Missing, |(exporter, slot)| {
        Resolution::Cell(exporter, slot)
    }))
}

fn file_at(files: &[LinkedFile], file: u32) -> Result<&LinkedFile, LinkGap> {
    files
        .get(file as usize)
        .ok_or(LinkGap::UnknownFile { file })
}

/// The file that request `request` of `file` names.
fn request_target(files: &[LinkedFile], file: u32, request: u32) -> Result<u32, LinkGap> {
    file_at(files, file)?
        .requests
        .get(request as usize)
        .copied()
        .filter(|target| (*target as usize) < files.len())
        .ok_or(LinkGap::UnresolvedRequest { file, request })
}

impl LinkedFile {
    /// The linking inputs of a compiled module, with `requests[i]` the file of its request `i`.
    pub fn of(program: &ResidualProgram, requests: Vec<u32>) -> Result<Self, LinkGap> {
        let slots = local_slots(program);
        let imports = program
            .module_imports()
            .iter()
            .map(|import| import_of(program, &slots, import))
            .collect::<Result<Vec<_>, _>>()?;
        let (exports, reexports) = match &program.module_link_plan {
            Some(plan) => link_plan_exports(program, &slots, plan)?,
            None => (Vec::new(), Vec::new()),
        };
        Ok(Self {
            requests,
            imports,
            exports,
            reexports,
        })
    }
}

type Slots<'a> = rustc_hash::FxHashMap<&'a str, u16>;

/// The first slot of each name of the module body's root function (`Function::local_atoms`).
fn local_slots(program: &ResidualProgram) -> Slots<'_> {
    let mut slots = Slots::default();
    let Some(root) = program.functions.first() else {
        return slots;
    };
    for (slot, atom) in root.local_atoms.iter().enumerate() {
        if let (Some(name), Ok(slot)) = (program.atoms.get(*atom as usize), u16::try_from(slot)) {
            slots.entry(name).or_insert(slot);
        }
    }
    slots
}

fn slot_of(slots: &Slots<'_>, local: &str) -> Result<u16, LinkGap> {
    slots.get(local).copied().ok_or_else(|| LinkGap::UnknownLocal {
        local: local.to_owned(),
    })
}

/// The index of the module request whose specifier is `source`.
fn request_index(program: &ResidualProgram, source: &str) -> Result<u32, LinkGap> {
    program
        .module_requests
        .iter()
        .position(|request| request.source == source)
        .and_then(|index| u32::try_from(index).ok())
        .ok_or_else(|| LinkGap::UnknownRequest {
            source: source.to_owned(),
        })
}

fn import_of(
    program: &ResidualProgram,
    slots: &Slots<'_>,
    import: &ModuleImportBinding,
) -> Result<LinkedImport, LinkGap> {
    let linked_phase = import.phase == ModuleRequestPhase::Evaluation;
    let imported = match &import.imported {
        ModuleImportName::Named(name) if linked_phase && import.module_type.is_none() => {
            ImportedName::Named(name.clone())
        }
        ModuleImportName::Namespace if linked_phase && import.module_type.is_none() => {
            ImportedName::Namespace
        }
        _ => ImportedName::Unbound,
    };
    Ok(LinkedImport {
        slot: slot_of(slots, &import.local)?,
        request: request_index(program, &import.source)?,
        imported,
    })
}

fn link_plan_exports(
    program: &ResidualProgram,
    slots: &Slots<'_>,
    plan: &ModuleLinkPlan,
) -> Result<(Vec<(String, u16)>, Vec<LinkedReexport>), LinkGap> {
    let exports = plan
        .locals
        .iter()
        .map(|(local, exported)| Ok((exported.clone(), slot_of(slots, local)?)))
        .collect::<Result<Vec<_>, LinkGap>>()?;
    let reexports = plan
        .reexports
        .iter()
        .map(|reexport| reexport_of(program, reexport))
        .collect::<Result<Vec<_>, LinkGap>>()?;
    Ok((exports, reexports))
}

fn reexport_of(
    program: &ResidualProgram,
    reexport: &ModuleReexport,
) -> Result<LinkedReexport, LinkGap> {
    Ok(match reexport {
        ModuleReexport::Named {
            source,
            imported,
            exported,
        } => LinkedReexport::Named {
            request: request_index(program, source)?,
            imported: imported.clone(),
            exported: exported.clone(),
        },
        ModuleReexport::Namespace { exported, .. } => LinkedReexport::Namespace {
            exported: exported.clone(),
        },
        ModuleReexport::Star { source } => LinkedReexport::Star {
            request: request_index(program, source)?,
        },
    })
}

#[cfg(test)]
mod tests;
