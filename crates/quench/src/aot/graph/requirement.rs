//! What a module graph leaves unresolved or unsupported: the requirements an image cannot meet on its own.

use std::path::PathBuf;

#[derive(Debug)]
pub enum GraphRequirement {
    DynamicRequire {
        from: PathBuf,
        offset: u32,
    },
    DynamicImport {
        from: PathBuf,
        offset: u32,
    },
    Unresolved {
        from: PathBuf,
        specifier: String,
        diagnostic: String,
    },
    NativeAddon {
        path: PathBuf,
    },
    Wasm {
        path: PathBuf,
    },
}

impl GraphRequirement {
    pub fn report(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Self::DynamicRequire { from, offset } => {
                json!({"kind": "dynamic_require", "from": from, "offset": offset})
            }
            Self::DynamicImport { from, offset } => {
                json!({"kind": "dynamic_import", "from": from, "offset": offset})
            }
            Self::Unresolved {
                from,
                specifier,
                diagnostic,
            } => {
                json!({"kind": "unresolved", "from": from, "specifier": specifier, "diagnostic": diagnostic})
            }
            Self::NativeAddon { path } => json!({"kind": "native_addon", "path": path}),
            Self::Wasm { path } => json!({"kind": "wasm", "path": path}),
        }
    }

    /// Non-literal `require`/`import` targets, which only full support can load at run time.
    pub fn is_dynamic_load(&self) -> bool {
        self.dynamic_load_demand().is_some()
    }

    /// The demand a dynamic load makes, named for compile refusals.
    pub fn dynamic_load_demand(&self) -> Option<String> {
        match self {
            Self::DynamicRequire { from, offset } => {
                Some(format!("dynamic require at {}:{offset}", from.display()))
            }
            Self::DynamicImport { from, offset } => {
                Some(format!("dynamic import at {}:{offset}", from.display()))
            }
            _ => None,
        }
    }
}
