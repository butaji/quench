//! The Lua edge of the new core: a chunk's tree from qc/lua-grammar.qc (parsed on the old VM by
//! `ql::lua::load::source`), printed as KQ quoted data by qc/kernel/lua-tree.lua. `qx luatree FILE.lua`
//! prints it; the laws run it through `kq_tree`.

use super::TrustedVmRaw;
use super::session::Session;

/// The printer's Lua source: a chunk returning the function that prints a tree.
const PRINTER: &str = include_str!("../../../../qc/kernel/lua-tree.lua");

/// The KQ text of the Lua chunk `src`, named `name`: its tree (see the printer's header), or Lua's
/// syntax error.
pub fn kq_tree(src: &[u8], name: &str) -> Result<String, String> {
    let mut s = Session::with_built_lua()?;
    let tree = ql::lua::load::source(&mut s.vm, src, name)?;
    let chunk = ql::lua::load::load(&mut s.vm, PRINTER.as_bytes(), "lua-tree.lua").map_err(|e| s.show(e))?;
    let node = match s.vm.call(chunk, &[]) {
        Ok(vs) => vs.first().copied().ok_or("the printer returned nothing")?,
        Err(e) => return Err(s.show(e)),
    };
    let text = match s.vm.call(node, &[tree]) {
        Ok(vs) => vs.first().copied().ok_or("the printer returned nothing")?,
        Err(e) => return Err(s.show(e)),
    };
    Ok(s.show(text))
}

/// `qx luatree FILE.lua`: prints the chunk's tree as KQ data.
pub fn command(args: &[String]) -> Result<(), String> {
    let [file] = args else {
        return Err("usage: qx luatree FILE.lua".into());
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    println!("{}", kq_tree(&src, file)?);
    Ok(())
}
