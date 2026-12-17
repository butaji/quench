local function flag(x)
    if x == 0 then return true end
    return false
end
local function mixed(x)
    if x == 0 then return false end
    if x == 1 then return true end
    return 0
end
local function count(n)
    local result = 0
    for i = 0, n - 1 do
        if flag(i & 1) then result = result + 1 end
        if not flag(i & 1) then result = result + 2 end
        if mixed(i & 3) then result = result + 4 end
        local x = flag(i & 1)
        if i & 2 ~= 0 then x = 0 end
        if x then result = result + 8 end
    end
    return result
end
print(count(100000))
