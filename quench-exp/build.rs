//! Links the Linux binaries with `link/text.ld`, which places the code every run executes as one
//! contiguous run at the start of the text (by static role: no profile, no training).

const TEXT: &str = "link/text.ld";

fn main() {
    println!("cargo::rerun-if-changed={TEXT}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
        println!("cargo::rustc-link-arg-bins=-Wl,-T,{dir}/{TEXT}");
    }
}
