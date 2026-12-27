require "tests.lib.rest" -- Arithmetic and order over every pair of kinds, by loops that turn hot: the short paths and the long one agree.
local inf, nan = math.huge, 0/0
local vs = {0, 1, -1, 3, 7, 64, -5, 1 << 53, math.maxinteger, math.mininteger, 0.0, -0.0, 0.5, 2.0, -2.5, 7.25, 1e300, 2^53, inf, -inf, nan, '10', '0x10', '2.5'}
local ops = {
  add = function(a, b) return a + b end, sub = function(a, b) return a - b end, mul = function(a, b) return a * b end,
  div = function(a, b) return a / b end, mod = function(a, b) return a % b end, idiv = function(a, b) return a // b end,
  pow = function(a, b) return a ^ b end, sq = function(a) return a ^ 2 end, half = function(a) return a / 2 end, up = function(a) return a + 0.5 end,
  band = function(a, b) return a & b end, shl = function(a, b) return a << b end, shr = function(a, b) return a >> b end, bxor = function(a, b) return a ~ b end,
  lt = function(a, b) return a < b end, le = function(a, b) return a <= b end, gt = function(a, b) return a > b end, ge = function(a, b) return a >= b end,
  eq = function(a, b) return a == b end, ne = function(a, b) return a ~= b end}
local names = {}; for n in pairs(ops) do names[#names + 1] = n end; table.sort(names)
local function text(ok, v) if not ok then return 'E:' .. tostring(v):gsub('^.-:%d+: ', '') end if v ~= v then return 'nan' end return math.type(v) and string.format(math.type(v) == 'integer' and '%d' or '%.17g', v) .. math.type(v):sub(1, 1) or tostring(v) end
for _, n in ipairs(names) do
  local f, h, first = ops[n], 0, {}
  for round = 1, 3 do
    for i, a in ipairs(vs) do for j, b in ipairs(vs) do
      local s = text(pcall(f, a, b)); local k = i * 100 + j
      if round == 1 then first[k] = s for c = 1, #s do h = (h * 31 + s:byte(c)) % 1000000007 end else assert(first[k] == s, n) end
    end end
    local x = 0; for i = 1, 3000 do local ok, v = pcall(f, i, 3) if v == true then x = x + 1 end end
    for i = 1, 3000 do local ok, v = pcall(f, i + 0.5, 3.5) if v == true then x = x + 1 end end
    if round == 3 then print(n, h, x) end
  end
end
local mt = {__add = function() return 'add' end, __shl = function() return 'shl' end, __le = function() return true end, __pow = function() return 'pow' end}; local o = setmetatable({}, mt)
for i = 1, 3 do print(o + 1, 1.5 + o, o << 2, o <= o, o ^ 2, pcall(function() return o - 1 end)) end
