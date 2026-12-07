// ---- modules (5.1 §5.3, `loadlib.c`): `require` asks each of `package.loaders` in turn ------
// A loader returns the function that opens the module, or a string saying where it looked.
// `$modules` holds the program's own module files, lowered with it (`lib.rs`).
const $package = $G.package;
// `package.loaded[name]` while its module opens: a second `require` of it is a loop.
const $opening = {__proto__: null};
function $preloadLoader(name) {
  const f = rawget($package.preload, name);
  return f === undefined ? "\n\tno field package.preload['" + name + "']" : f;
}
function $programLoader(name) {
  const f = $modules[name];
  return f === undefined ? "" : f;
}
// Each `;`-separated template of `path` with `?` replaced by `name` (dots made slashes).
function $searchPath(name, path, field) {
  if (typeof path !== "string") $err("'package." + field + "' must be a string");
  const stem = name.split(".").join("/");
  let tried = "";
  for (const template of path.split(";")) {
    const file = template.split("?").join(stem);
    try { if ($fs.statSync(file).isFile()) return {file}; } catch (e) { /* not there */ }
    tried += "\n\tno file '" + file + "'";
  }
  return {tried};
}
function $luaLoader(name) {
  const found = $searchPath(name, $package.path, "path");
  if (found.file === undefined) return found.tried;
  const f = loadfile(found.file);
  if (f === undefined) { const message = $r[1]; $n = 1; $err("error loading module '" + name + "' from file '" + found.file + "':\n\t" + message); }
  return f;
}
// C libraries cannot load here; their loaders report where they would have looked.
function $cLoader(name) {
  const found = $searchPath(name, $package.cpath, "cpath");
  return found.file === undefined ? found.tried : "\n\tno loader for C library '" + found.file + "'";
}
function $cRootLoader(name) {
  const dot = name.indexOf(".");
  return dot < 0 ? "" : $cLoader(name.slice(0, dot));
}
function $require(name) {
  name = $tostr(name);
  const have = $loaded[name];
  if ($truthy(have)) {
    if (have === $opening) $err("loop or previous error loading module '" + name + "'");
    return have;
  }
  let tried = "";
  for (let i = 1; ; i++) {
    const loader = $package.loaders[i];
    if (loader === undefined) $err("module '" + name + "' not found:" + tried);
    const found = loader(name);
    $n = 1;
    if (typeof found === "function") return $openModule(name, found);
    if (typeof found === "string") tried += found;
  }
}
// Run the opener: its result, else what it left in `package.loaded`, else true, is the module.
function $openModule(name, opener) {
  $loaded[name] = $opening;
  const v = opener(name);
  $n = 1;
  if (v !== undefined) $loaded[name] = v;
  if ($loaded[name] === $opening) $loaded[name] = true;
  return $loaded[name];
}
// The table at dotted `name` under `t`, created as needed (`luaL_findtable`); undefined when a
// part names a value that is not a table.
function $findTable(t, name) {
  for (const part of name.split(".")) {
    let next = rawget(t, part);
    if (next === undefined) { next = {__proto__: null}; rawset(t, part, next); }
    if (typeof next !== "object") return undefined;
    t = next;
  }
  return t;
}
// `module(name, ...)`: the module's table becomes the environment of the function calling it.
function module(name, ...options) {
  if (typeof name !== "string") $err("bad argument #1 to 'module' (string expected, got " + $type(name) + ")");
  let mod = $loaded[name];
  if (typeof mod !== "object" || mod === $opening) {
    mod = $findTable($genv, name);
    if (mod === undefined) $err("name conflict for module '" + name + "'");
    $loaded[name] = mod;
  }
  if ($index_get(mod, "_NAME") === undefined) {
    mod._M = mod;
    mod._NAME = name;
    mod._PACKAGE = name.slice(0, name.lastIndexOf(".") + 1);
  }
  if ($frames.length === $frameBase) $err("'module' not called from a Lua function");
  setfenv(1, mod);
  for (const option of options) { option(mod); $n = 1; }
  $r = $none; $n = 0;
}
// `package.seeall`: the module reads globals through `__index`.
function $seeall(mod) {
  const mt = $mtOf(mod) ?? {__proto__: null};
  mt.__index = $genv;
  setmetatable(mod, mt);
}
Object.assign($package, {
  loaders: {__proto__: null, 1: $preloadLoader, 2: $programLoader, 3: $luaLoader, 4: $cLoader, 5: $cRootLoader},
  seeall: $seeall,
  loadlib: () => $results([undefined, "dynamic libraries not enabled; check your Lua installation", "absent"]),
});
$G.module = module;
