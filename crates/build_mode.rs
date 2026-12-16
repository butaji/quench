//! Build-time projections selected by the workspace's Cargo commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuildMode {
    Native,
    WithoutStencils,
    Check,
}

/// Cargo tracks option_env! as an input to each build script. Select the
/// projection before code generation so checks omit native-only builders.
pub const MODE: BuildMode = match option_env!("QUENCH_NO_STENCILS") {
    Some(value) => BuildMode::select(value),
    None => BuildMode::Native,
};

impl BuildMode {
    const fn select(value: &str) -> Self {
        match value.as_bytes() {
            b"" => Self::Native,
            b"check" => Self::Check,
            _ => Self::WithoutStencils,
        }
    }
}

pub const CHECK: bool = matches!(MODE, BuildMode::Check);

pub fn configure() {
    println!("cargo::rustc-check-cfg=cfg(quench_check)");
    if CHECK {
        println!("cargo::rustc-cfg=quench_check");
    }
}

#[test]
fn disabling_stencils_alone_keeps_native_image_support() {
    assert_eq!(BuildMode::select(""), BuildMode::Native);
    assert_eq!(BuildMode::select("1"), BuildMode::WithoutStencils);
    assert_eq!(BuildMode::select("check"), BuildMode::Check);
}
