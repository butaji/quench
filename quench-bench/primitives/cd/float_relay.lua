local function scale(x) return x * 2 end

local function run(n)
    local v = {x = n / 2}
    if scale(v.x) > 25 then return 26 end
    return 24
end
print(run(arg[1] and 27 or 23))
