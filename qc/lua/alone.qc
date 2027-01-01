;; QUENCH AS THE PROGRAM `lua`: what stands before the name of the file (-e -l -i -v -W -E - --), and LUA_INIT, LUA_PATH and LUA_CPATH. This is a text of Lua, read
;; only when one of them is there. It gets the name of the program, whether somebody sits in front of it, and all that was given.
(use "lua/system.qc")
(def (alone-text) "
local prog, tty, handler = ...
local list, count = {select(4, ...)}, select('#', ...) - 3
local stderr, getenv, exit, load, loadfile, pcall, xpcall, type, tostring, require, unpack, pack =
  io.stderr, os.getenv, os.exit, load, loadfile, pcall, xpcall, type, tostring, require, table.unpack, table.pack

local function say(m) stderr:write(prog and prog .. ': ' or '', m, '\\n') end
local function wrong(m)
  say(m)
  stderr:write('usage: ', prog, ' [options] [script [args]]\\n-e stat, -l mod, -l g=mod, -i, -v, -E, -W, --, -: as in Lua 5.4; --no-jit before them\\n',
    '       ', prog, ' aot FILE OUT\\n')
  exit(1)
end
local function done(ok, ...)
  if ok then return ok, ... end
  say((...))
  return ok
end
local function run(f, m, ...)
  if not f then return done(f, m) end
  return done(xpcall(f, handler, ...))
end
local function must(...) if not run(...) then exit(1, true) end end
-- Who names `debug` is told the line, so an error in a text from the command line has one.
local function text(s, name)
  local f, m = load(s, name)
  return f and load('if nil then local _ = debug end ' .. s, name) or f, m
end

local script, code, words, ask, version = count + 1, false, {}
local i, named = 1
while i <= count do
  local o = list[i]
  local c = o:sub(2, 2)
  if o:sub(1, 1) ~= '-' or o == '-' then script = i break end
  if o == '--' then script, named = i + 1, true break end
  if (c == 'e' or c == 'l') then
    local x = o:sub(3)
    if x == '' then
      i = i + 1
      x = list[i]
      if not x or x:sub(1, 1) == '-' then wrong(\"'\" .. o .. \"' needs argument\") end
    end
    words[#words + 1] = {c, x}
    code = code or c == 'e'
  elseif #o == 2 and (c == 'i' or c == 'v' or c == 'W' or c == 'E') then
    words[c] = true
  else wrong(\"unrecognized option '\" .. o .. \"'\") end
  i = i + 1
end
ask, version = words.i, words.v or words.i

local sign = 'Lua 5.4, compiled by Quench. Lua is made by Lua.org, PUC-Rio'
if version then print(sign) end
arg = {}
local from = script <= count and script or 0
for k = 1, count do arg[k - from] = list[k] end
arg[-from] = prog

if not words.E then
  for k, name in pairs{path = 'LUA_PATH', cpath = 'LUA_CPATH'} do
    local s, old = getenv(name .. '_5_4') or getenv(name), package[k]
    if s then
      local a, b = s:find(';;', 1, true)
      if a then s = (a > 1 and s:sub(1, a) or '') .. old .. (b < #s and s:sub(b) or '') end
      package[k] = s
    end
  end
  for _, name in ipairs{'LUA_INIT_5_4', 'LUA_INIT'} do
    local s = getenv(name)
    if s then
      if s:sub(1, 1) == '@' then must(loadfile(s:sub(2))) else must(text(s, '=' .. name)) end
      break
    end
  end
end
if words.W then warn('@on') end
for _, w in ipairs(words) do
  if w[1] == 'e' then must(text(w[2], '=(command line)'))
  else
    local g, name = w[2]:match('^([^=]*)=(.*)$')
    name = name or w[2]
    must(function() _G[g or name:match('^[^-]*')] = require(name) end)
  end
end

local function prompt(name, usual)
  local p = _G[name]
  return p == nil and usual or tostring(p)
end
local function line(name, usual)
  io.write(prompt(name, usual))
  local s = io.read()
  if s and not tty then io.write(s, '\\n') end      -- as readline does
  return s
end
local function asked()
  local s = line('_PROMPT', '> ')
  if not s then return end
  s = s:gsub('^=', 'return ')
  local f = text('return ' .. s, '=stdin')
  if f then return true, f end
  while true do
    local f, m = text(s, '=stdin')
    if f or m:sub(-5) ~= '<eof>' then return true, f, m end
    local more = line('_PROMPT2', '>> ')
    if not more then return true, f, m end
    s = s .. '\\n' .. more
  end
end
local function asks()
  local name = prog
  prog = nil
  while true do
    local on, f, m = asked()
    if not on then break end
    local r = pack(run(f, m))
    if r[1] and r.n > 1 then
      local ok, m = pcall(function() _G.print(unpack(r, 2, r.n)) end)
      if not ok then say(\"error calling 'print' (\" .. tostring(m) .. ')') end
    end
  end
  io.write('\\n')
  prog = name
end

if script <= count then
  local name = list[script]
  if name == '-' and not named then name = nil end
  local f, m = loadfile(name)
  if f then
    must(function() if type(arg) ~= 'table' then error(\"'arg' is not a table\", 0) end end)
    must(f, nil, unpack(arg))
  else must(f, m) end
end
if ask then asks()
elseif script > count and not code and not words.v then
  if tty then print(sign) asks() else must(loadfile()) end
end
")
(closed (run-alone (l val)) val
  (let (name (integer-get (loadv ROOTS R-ARG) (int-word 0)) l (list-with (list-with (list-2 name (val (if (terminal? 0) TRUE FALSE))) (list-1 (closure-with lib-last-words (val 0)))) l))
    (do (if (load8 SOURCE-OPEN 0) (do (sys 3 (load8 SOURCE-OPEN 0)) (store8 SOURCE-OPEN 0 0))) (store8 ROOTS R-CHUNK (str-text "=quench"))
        (let (r (read-chunk text-parsed (str-text (alone-text)))) (if (int? r) (lua-call-list (main-closure (int48 r)) l) (throw r))) (val TRUE))))
;; Is something given that only it knows? A word that begins with `-`, no word at all, or one of these names.
(def (env-named? sp)
  (rec go (p (+ sp 16 (* 8 (load8 sp 0)))) (let (e (load8 p 0)) (if (= e 0) 0 (or (= (load4 e 0) 0x5f41554c) (go (+ p 8)))))))
(def (alone? sp at) (or (>= at (load8 sp 0)) (= (load1 (load8 sp (* 8 (+ at 1))) 0) '-') (env-named? sp)))
