local nan, inf, big = 0/0, 1/0, 9007199254740993
local vals = {0, -0.0, 1, 1.0, -1, 2.5, -2.5, nan, inf, -inf, big, math.maxinteger, math.mininteger, "3"}
local function ops(a, b) return a / b, a <= b, a >= b, a < b, a > b end
local function text(x) return x ~= x and "nan" or tostring(x) end
local out, sum = {}, 0
for r = 1, 40 do
  for i, a in ipairs(vals) do
    for j, b in ipairs(vals) do
      local good, d, le, ge, lt, gt = pcall(ops, a, b)
      if good then
        local at = i .. "," .. j
        local s = text(d) .. (le and "l" or "-") .. (ge and "g" or "-") .. (lt and "L" or "-") .. (gt and "G" or "-")
        assert(out[at] == nil or out[at] == s, at)
        out[at] = s
        if type(a) == "number" and type(b) == "number" and a == a and b == b then assert(le == (lt or a == b) and ge == (gt or a == b), at) end
      else assert(type(a) ~= type(b) or a == "3") end
    end
  end
end
for i = 1, 20000 do sum = sum + i / 2; if i / 4 <= 2.5 then sum = sum - 1 end if i / 4 >= 2.5 then sum = sum + 1 end end
assert(sum == 100005000.0 + 19991 - 10)
assert(math.maxinteger / 1 == 2^63 and 7 / 2 == 3.5 and 1 / 0 == inf and -1 / 0 == -inf and 0 / 0 ~= 0 / 0 and big / 1 == 9007199254740992.0)
if arg and arg[1] == "show" then for i = 1, #vals do for j = 1, #vals do print(i, j, out[i .. "," .. j]) end end end
print("ok")
