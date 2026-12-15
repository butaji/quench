//! The closed world of an image as the projection's program: each file of a module graph's initialization order (the
//! entry last) lowered to its own program, realm, path and linking inputs. A file alone in its image has no linking
//! inputs, as a single-file image never had (`LinkedFile::default`).
use super::Realm;
use super::refusal::Rule;
use crate::aot::closed_world::FileSpec;
use quench_rows::Projection;
use quench_rows::lifecycle::Subject;
use quench_rows::snapshot::Snapshot;
use quench_runtime::ResidualProgram;
use quench_runtime::staged::abstract_modules::LinkedFile;

/// The request target of a specifier the graph resolves to no file of the image (a builtin, or a file no evaluation
/// reaches). `LinkedFile` names no file for it, so an import of it is refused where its binding is read.
const NO_FILE: u32 = u32::MAX;

/// One file lowered: its program, the realm its stage starts from, its path and its linking inputs.
pub(super) struct LoweredFile {
    pub(super) program: ResidualProgram,
    pub(super) path: String,
    pub(super) realm: Realm,
    pub(super) linked: LinkedFile,
}

/// The closed world of an image: its files in initialization order, the entry last. It is the AOT projection's program.
pub(super) struct Closed(Vec<LoweredFile>);

impl Closed {
    /// The files, in initialization order.
    pub(super) fn files(&self) -> &[LoweredFile] {
        &self.0
    }

    /// The entry file, which initializes last.
    pub(super) fn entry(&self) -> &LoweredFile {
        self.0.last().expect("an image holds its entry file")
    }
}

impl<P: Projection<Program = Closed>> Subject<P> for Closed {
    fn project_on(&self, target: &mut P, snapshot: &Snapshot) -> Result<P::Residual, P::Refusal> {
        target.project_program(self, snapshot)
    }
}

impl FileSpec {
    fn lower(&self, several: bool) -> Result<LoweredFile, Rule> {
        let (program, realm) = super::specialized(self.path())?;
        let linked = match several {
            true => LinkedFile::of(&program, self.requests(&program))
                .map_err(|gap| Rule::Link(format!("{gap:?}")))?,
            false => LinkedFile::default(),
        };
        let path = self.path().canonicalize().unwrap_or_else(|_| self.path().to_owned());
        Ok(LoweredFile { program, path: path.display().to_string(), realm, linked })
    }

    /// `requests[i]`: the index in the image of the file that request `i` of `program` names.
    fn requests(&self, program: &ResidualProgram) -> Vec<u32> {
        program
            .module_requests()
            .iter()
            .map(|request| self.target(&request.source).map_or(NO_FILE, |id| id.raw()))
            .collect()
    }
}

/// Lowers the files of an image, in order. Several files link to one another; one file does not.
pub(super) fn lower(specs: &[FileSpec]) -> Result<Closed, Rule> {
    let several = specs.len() > 1;
    specs
        .iter()
        .map(|spec| spec.lower(several))
        .collect::<Result<Vec<_>, Rule>>()
        .map(Closed)
}
