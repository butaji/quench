local function minimum(current)
    while current.left do
        current = current.left
    end
    return current.x
end

local root = {left = nil, x = 24}
if arg[1] then root.left = {left = nil, x = 26} end
print(minimum(root))
