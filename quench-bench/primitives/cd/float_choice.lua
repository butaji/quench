local function scale(x) return x * 2 end

local function run(present)
    local v = {x = present and 13.5 or 11.5}
    if scale(v.x) > 25 then return 26 end
    return 24
end
print(run(arg[1]))
