local function value() return 24 end
local function visit(fn) return fn(value()) end
local function observe(fn) return fn(value()) end

local function update()
    local record = { x = 0 }
    local output = { x = 0 }
    visit(function(x) record.x = x end)
    observe(function() output.x = record.x end)
    return output.x
end

local result = 0
for i = 1, 2 do result = update() end
assert(result == 24 and "ok" or nil, "bad update")
print(result + (arg[1] and 2 or 0))
