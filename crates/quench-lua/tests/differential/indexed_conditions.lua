local reads = 0
local values = setmetatable({true, false, 0, "", {}}, {
    __index = function(_, i)
        reads = reads + 1
        if i == 6 then return false end
        if i == 7 then error("read") end
        return 0
    end
})
local function scan(t)
    local yes, no = 0, 0
    for i = 1, 6 do
        if t[i] then yes = yes + i end
        if not t[i] then no = no + i end
    end
    return yes, no
end
for i = 1, 200 do
    if i == 101 then values[2] = nil end
    local yes, no = scan(values)
    if i == 100 or i == 200 then print(yes, no, reads) end
end
local ok = pcall(function()
    if values[7] then reads = -1 end
end)
print(ok, reads)
