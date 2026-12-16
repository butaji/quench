-- AWFY Permute/Towers/Queens primitive: deep recursion through self-method calls that update a counter field on self.
local rounds = tonumber(arg and arg[1]) or 150
local P = {}
P.__index = P
function P:visit(n)
    self.count = self.count + 1
    if n ~= 0 then
        local n1 = n - 1
        self:visit(n1)
        for _ = 1, n do
            self:visit(n1)
        end
    end
end
local total = 0
for _ = 1, rounds do
    local p = setmetatable({count = 0}, P)
    p:visit(7)
    total = (total + p.count) % 1000000007
end
print(total)
