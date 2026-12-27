require "tests.lib.rest" -- Every arithmetic operator on whole numbers, floats, numeral texts and wrong kinds, at a site with a literal, a site without and a site whose name was given a float: the same answers cold and compiled.
local vals = { 0, 1, -1, 7, -7, 3, -3, 5.5, -5.5, 0.0, 2.0, math.maxinteger, math.mininteger, "10", "0x10", "x", {}, true, 1e308 }
local ops = { "+", "-", "*", "/", "%", "//", "^", "&", "|", "~", "<<", ">>", "<", "<=", ">", ">=", "==", "~=" }
local function show(ok, v)
  if not ok then return "error: " .. tostring(v):gsub("^.-:%d+: ", ""):gsub("table: %S+", "table") end
  if v ~= v then return "nan" end
  return math.type(v) and math.type(v) .. " " .. string.format(math.type(v) == "integer" and "%d" or "%.14g", v) or tostring(v)
end
local rounds = tonumber(arg and arg[1]) or 50000
local sum, lines = 0, {}
local function note(s) for i = 1, #s do sum = (sum * 31 + s:byte(i)) % 1000000007 end end
for _, op in ipairs(ops) do
  local f = load("return function(a, b) return a " .. op .. " b end")()
  for i = 1, rounds do f(i, 3) pcall(f, i + 0.5, 2.0) end
  for _, a in ipairs(vals) do
    for _, b in ipairs(vals) do note(op .. show(pcall(f, a, b))) end
  end
  for _, c in ipairs { "3", "-3", "1", "0", "2.5" } do
    local g = load("local function g(a) return a " .. op .. " " .. c .. " end return g")()
    if not (c == "0" and (op == "%" or op == "//")) then for i = 1, rounds do pcall(g, i) end end
    for _, a in ipairs(vals) do note(op .. c .. show(pcall(g, a))) end
  end
  if op == "+" or op == "-" or op == "*" or op == "/" then
    for _, e in ipairs { "a " .. op .. " 2", "3 " .. op .. " a", "a " .. op .. " 0", "-a " .. op .. " (a " .. op .. " 9007199254740993)" } do
      local h = load("local function h(a) if a == nil then a = 0.5 end return " .. e .. " end return h")()
      for i = 1, rounds do h(i + 0.5) end
      for _, a in ipairs(vals) do note(e .. show(pcall(h, a))) end
    end
  end
  lines[#lines + 1] = op .. " " .. sum
end
print(table.concat(lines, "\n"))
