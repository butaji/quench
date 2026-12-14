//! Build-time projections selected by the workspace's Cargo commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuildMode {
    Native,
    WithoutStencils,
    Check,
}

impl BuildMode {
    fn select(value: &str) -> Self {
        match value {
            "" => Self::Native,
            "check" => Self::Check,
            _ => Self::WithoutStencils,
        }
    }

    pub fn configure() -> Self {
        const INPUT: &str = "QUENCH_NO_STENCILS";
        println!("cargo::rerun-if-env-changed={INPUT}");
        println!("cargo::rustc-check-cfg=cfg(quench_check)");
        let mode = Self::select(&std::env::var(INPUT).unwrap_or_default());
        if mode == Self::Check {
            println!("cargo::rustc-cfg=quench_check");
        }
        mode
    }
}

#[test]
fn disabling_stencils_alone_keeps_native_image_support() {
    assert_eq!(BuildMode::select(""), BuildMode::Native);
    assert_eq!(BuildMode::select("1"), BuildMode::WithoutStencils);
    assert_eq!(BuildMode::select("check"), BuildMode::Check);
}
