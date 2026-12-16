-- AWFY CD primitive: search a balanced binary tree of integer keys by pointer chasing with a compare per level.
local searches = tonumber(arg and arg[1]) or 2000000
local function build(lo, hi)
    if lo > hi then return nil end
    local mid = math.floor((lo + hi) / 2)
    return {key = mid, left = build(lo, mid - 1), right = build(mid + 1, hi)}
end
local root = build(1, 1023)
local found = 0
for s = 1, searches do
    local k = (s * 37) % 1100
    local x = root
    while x and x.key ~= k do
        if k < x.key then x = x.left else x = x.right end
    end
    if x then found = found + 1 end
end
print(found)
