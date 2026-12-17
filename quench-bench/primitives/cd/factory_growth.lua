local function allocate(n)
    return {n = n}
end
local Vector = {}
function Vector:advance()
    if self.last_idx > self.storage.n then
        self.storage = allocate(2 * self.storage.n)
    end
    self.last_idx = self.last_idx + 1
end
function Vector.new()
    return setmetatable({storage = {n = 10}, last_idx = 1}, {__index = Vector})
end
local n = arg[1] and 21 or 11
local v = Vector.new()
for i = 1, n do v:advance() end
print(v.storage.n)
