local function visit(fn) fn() end
local function observe(fn) fn() end

local function update()
    local record = { x = 0 }
    local output = { x = 0 }
    visit(function() record.x = 24 end)
    observe(function() output.x = record.x end)
    return output.x
end

local result = 0
for i = 1, 2 do result = update() end
print(result + (arg[1] and 2 or 0))
