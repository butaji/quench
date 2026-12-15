-- Evaluate a shared expression tree through inherited methods. Leaves
-- return a value and its weight, branches a single weighted subtotal.
local branch = {}
function branch:weighted(value, weight)
    return value * (weight or 1)
end
function branch:eval()
    local left = self:weighted(self.left:eval())
    return left + self:weighted(self.right:eval())
end

local leaf = {}
function leaf:eval() return self.value, self.weight end
local function tree(depth)
    if depth == 0 then
        return setmetatable({value = 3, weight = 2}, {__index = leaf})
    end
    local child = tree(depth - 1)
    return setmetatable({left = child, right = child}, {__index = branch})
end

local root = tree(7)
local total = 0
for i = 1, 32 do total = total + root:eval() end
print(total)
