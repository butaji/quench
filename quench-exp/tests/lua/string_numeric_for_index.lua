local s = "hello"
local out = {}
for i = #s, 1, -1 do out[#out + 1] = s:sub(i, i) end
print(table.concat(out))
local count = {}
for ch in ("mississippi"):gmatch(".") do count[ch] = (count[ch] or 0) + 1 end
print(count.m, count.i, count.s, count.p)
