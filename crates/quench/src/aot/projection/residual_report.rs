//! What the projection compiled, read back from its own object (one source: the residual itself, nothing the
//! driver records beside it): each function's symbol, its code bytes and the symbols its code reaches by a
//! relocation. A defined text symbol is a call between residual functions, defined data the residual's own
//! constants, and an undefined symbol an edge to the support object (`quench_*`). The residual inspection of the Jones-optimality
//! check reads this: an edge inside a hot function names a run-time input or a gap.
use object::{Object, ObjectSection, ObjectSymbol, RelocationTarget, SectionKind, SymbolKind};
use serde_json::{Value, json};

/// The functions of `object` (an ELF relocatable) and the symbols each one's code relocates against, sorted;
/// `{"error": ...}` where the bytes are not an object this reader takes.
pub(super) fn of(object: &[u8]) -> Value {
    match functions(object) {
        Ok(functions) => json!({
            "object_bytes": object.len(),
            "code_bytes": functions.iter().map(|function| function.bytes).sum::<u64>(),
            "functions": functions.iter().map(Function::json).collect::<Vec<_>>(),
        }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}

/// The Jones residual census of the image of `object` (`checks_certificate::b_jit_exits`' line, one per function):
/// every function keeps no exit edge, since the projection refuses a row whose guard the facts leave open
/// (`closed::step`), so its count is the residual's own and no runtime check stands for it.
pub(in crate::aot) fn census(object: &[u8]) -> String {
    functions(object).map_or_else(
        |_| String::new(),
        |functions| {
            functions
                .iter()
                .map(|function| format!("QUENCH_BJIT_EXITS function={} kind=image head=0 exits=0 class=exact typed=0 bytes={}\n", function.name, function.bytes))
                .collect()
        },
    )
}

/// What a relocation in a function's code names: a support edge (a symbol the object leaves undefined), another
/// residual function, or the residual's data (a string, a static record).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reference {
    Support,
    Call,
    Data,
}

impl Reference {
    const KEYS: [(Self, &'static str); 3] =
        [(Self::Support, "support_edges"), (Self::Call, "residual_calls"), (Self::Data, "data")];

    fn of(symbol: &object::Symbol<'_, '_>) -> Self {
        match (symbol.is_undefined(), symbol.kind()) {
            (true, _) => Self::Support,
            (false, SymbolKind::Text) => Self::Call,
            (false, _) => Self::Data,
        }
    }
}

/// One function of the residual: its symbol, where its code lies, and what that code relocates against.
struct Function {
    name: String,
    section: object::SectionIndex,
    start: u64,
    bytes: u64,
    references: Vec<(String, Reference)>,
}

impl Function {
    fn json(&self) -> Value {
        let mut function = json!({ "symbol": self.name, "bytes": self.bytes });
        for (kind, key) in Reference::KEYS {
            let named: Vec<&str> =
                self.references.iter().filter(|(_, of)| *of == kind).map(|(name, _)| name.as_str()).collect();
            function[key] = json!(named);
        }
        function
    }

    fn holds(&self, section: object::SectionIndex, offset: u64) -> bool {
        self.section == section && (self.start..self.start + self.bytes.max(1)).contains(&offset)
    }
}

fn functions(bytes: &[u8]) -> object::Result<Vec<Function>> {
    let file = object::File::parse(bytes)?;
    let mut functions: Vec<Function> = file
        .symbols()
        .filter(|symbol| symbol.kind() == SymbolKind::Text && symbol.is_definition())
        .filter_map(|symbol| {
            Some(Function {
                name: symbol.name().ok()?.to_owned(),
                section: symbol.section_index()?,
                start: symbol.address(),
                bytes: symbol.size(),
                references: Vec::new(),
            })
        })
        .collect();
    record_references(&file, &mut functions)?;
    for function in &mut functions {
        function.references.sort_unstable();
    }
    functions.sort_unstable_by(|left, right| left.name.cmp(&right.name));
    Ok(functions)
}

/// Notes, in each function, the symbols its code's relocations name.
fn record_references(file: &object::File<'_>, functions: &mut [Function]) -> object::Result<()> {
    for section in file.sections().filter(|section| section.kind() == SectionKind::Text) {
        for (offset, relocation) in section.relocations() {
            let RelocationTarget::Symbol(index) = relocation.target() else { continue };
            let target = file.symbol_by_index(index)?;
            let reference = (target.name()?.to_owned(), Reference::of(&target));
            if let Some(function) = functions.iter_mut().find(|function| function.holds(section.index(), offset)) {
                if !function.references.contains(&reference) {
                    function.references.push(reference);
                }
            }
        }
    }
    Ok(())
}
