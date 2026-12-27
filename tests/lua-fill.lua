require "tests.lib.rest" local function fill(n)
    local a = {}
    for i = 1, n do a[i] = false end
    return a
end

for _, n in ipairs({-3, 0, 1, 4, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 63, 127, 129, 4097, 2.75, "3"}) do
    local a = fill(n)
    local count = math.max(0, math.floor(tonumber(n)))
    assert(#a == count)
    for i = 1, count do assert(a[i] == false) end
    a[count + 1] = 42
    assert(#a == count + 1 and a[count + 1] == 42)
    a[count + 1] = nil
    assert(#a == count)
end

assert(#fill(0/0) == 0 and #fill("3.75") == 3)
local ok, err = pcall(fill, {})
assert(not ok and err:find("bad 'for' limit", 1, true))
for _, n in ipairs({524287, 524288, 524289, 1048582}) do
    local a = fill(n)
    collectgarbage("collect")
    assert(#a == n and a[1] == false and a[n] == false and a[n + 1] == nil)
    for i = 524288, n, 524288 do assert(a[i] == false and a[i - 1] == false) end
    a[n + 1] = 42
    assert(#a == n + 1 and a[n + 1] == 42)
end

local reads, limits = 0, 0
local arrays = {{}, {}, {}}
do
    local _ENV = setmetatable({}, {__index=function(_, key)
        if key == "limit" then
            limits = limits + 1
            return "3"
        end
        reads = reads + 1
        return arrays[reads]
    end})
    for i = 1, 0 do target[i] = false end
    for i = 1, limit do target[i] = true end
end
assert(limits == 1 and reads == 3)
for i = 1, 3 do assert(arrays[i][i] == true) end

local x = {}
for i = 1, 7 do x[i] = 1.5 end
assert(x[7] == 1.5 and #x == 7)
local y = {}
for i = 1, 10, 2 do y[i] = true end
assert(y[9] and y[2] == nil)
local hits = 0
local z = setmetatable({}, {__newindex=function() hits = hits + 1 end})
for i = 1, 5 do z[i] = true end
assert(hits == 5 and z[1] == nil)
local t = {}
for i = 1, 5 do t[i] = i end
assert(t[5] == 5)
assert(not pcall(function()
    local a = {}
    for a = 1, 3 do a[a] = true end
end))
assert(not pcall(function()
    local a = {}
    for i = 1, a do a[i] = true end
end))
local weak = {false, true, false}
setmetatable(weak, {__mode = "v"})
assert(weak[1] == false and weak[3] == false)
local sparse = {}
for i = 1, 12 do sparse[i] = false end
for i = 2, 11 do sparse[i] = nil end
sparse[13] = 7
assert(sparse[1] == false and sparse[12] == false and sparse[13] == 7)
local packed = table.pack(nil, false, nil, 4, nil)
assert(packed.n == 5 and packed[2] == false and packed[4] == 4)
assert(packed[1] == nil and packed[3] == nil and packed[5] == nil)
assert(table.pack().n == 0 and table.pack(nil, nil).n == 2)
print("Lua fill ok")
