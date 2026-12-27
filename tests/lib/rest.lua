-- Library functions of Lua 5.4 that AWFY doesn't use, so Quench doesn't have them: the tests that need one take it from here.
table = {}
math.huge, math.pi = 1 / 0, 3.141592653589793
math.maxinteger, math.mininteger = 0x7fffffffffffffff, -0x7fffffffffffffff - 1
function math.type(x)
  if type(x) ~= "number" then return nil end
  return tostring(x):match("^%-?%d+$") and "integer" or "float"
end
function math.ceil(x) return -math.floor(-x) end
function math.min(a, b) if b < a then return b end return a end
function table.concat(t, sep)
  local s = ""
  for i = 1, #t do s = s .. (i > 1 and sep or "") .. t[i] end
  return s
end
function table.pack(...) return { n = select("#", ...), ... } end
function table.remove(t, at)
  local n = #t
  local v = t[at or n]
  for i = at or n, n do t[i] = t[i + 1] end
  return v
end
function table.sort(t)
  for i = 2, #t do
    local v, j = t[i], i - 1
    while j > 0 and v < t[j] do t[j + 1] = t[j]; j = j - 1 end
    t[j + 1] = v
  end
end
local code, upper = {}, {}
for i = 0, 255 do
  local c = string.format("%c", i)
  code[c] = i
  upper[c] = c:match("%l") and string.format("%c", i - 32) or c
end
function string.char(i) return string.format("%c", i) end
function string.byte(s, i) return code[s:sub(i or 1, i or 1)] end
function string.len(s) return #(s .. "") end
function string.upper(s)
  s = s .. ""
  local r = ""
  for i = 1, #s do r = r .. upper[s:sub(i, i)] end
  return r
end
function string.rep(s, n)
  local r = ""
  while n > 0 do
    if n % 2 == 1 then r = r .. s end
    s, n = s .. s, n // 2
  end
  return r
end
function string.find(s, p, from, plain)
  if not plain then return s:match("()" .. p) end
  for i = from, #s - #p + 1 do if s:sub(i, i + #p - 1) == p then return i end end
end
-- The replacement is a text; "^" in front of the pattern allows one match.
function string.gsub(s, p, by)
  local r, n, at = "", 0, 1
  while true do
    local first, last = s:match(p:sub(1, 1) == "^" and "^()" .. p:sub(2) .. "()" or "()" .. p .. "()", at)
    if not first then return r .. s:sub(at), n end
    r, n, at = r .. s:sub(at, first - 1) .. by, n + 1, last
    if p:sub(1, 1) == "^" then return r .. s:sub(at), n end
  end
end
