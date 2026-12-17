-- Resolve inherited settings from a tree of scopes. Zero is a valid override.
local scopes = {}
for i = 1, 255 do
    local setting = nil
    if i % 5 == 0 then setting = i % 11 end
    scopes[i] = {parent = scopes[math.floor(i / 2)], setting = setting}
end

local function resolve(scope)
    while scope do
        if scope.setting ~= nil then return scope.setting end
        scope = scope.parent
    end
    return 17
end

local function scan()
    local total = 0
    for i = 1, #scopes do total = total + resolve(scopes[i]) end
    return total
end

local sum = 0
for i = 1, 32 do sum = sum + scan() end
print(sum)
