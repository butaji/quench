local function write(t, k)
    t[k] = false
    t[k + 1] = true
    t[k + 2] = 17
    t[k + 3] = 2.5
end
local plain = {}
write(plain, 1)
assert(plain[1] == false and plain[2] and plain[3] == 17 and plain[4] == 2.5)
plain[1] = nil
assert(plain[1] == nil)
local seen = {}
local proxy = setmetatable({}, {__newindex = function(_, k, v)
    seen[#seen + 1] = {k, v}
end})
write(proxy, 4)
assert(#seen == 4 and seen[1][1] == 4 and seen[1][2] == false)
assert(seen[2][2] == true and seen[3][2] == 17 and seen[4][2] == 2.5)
local calls = 0
local function key() calls = calls + 1; return 1 end
proxy[key()] = false
assert(#seen == 5 and calls == 1 and seen[5][2] == false)
print("Lua literal stores ok")
