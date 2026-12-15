
        local methods = {kind = "branch"}
        local function tree(depth)
            if depth == 0 then return setmetatable({value=1}, {}) end
            local child = tree(depth - 1)
            return setmetatable({left=child, right=child}, {__index=methods})
        end
        local root = tree(9)
        for i = 1, 9 do
            assert(root.kind == "branch" and root.left == root.right)
            root = root.left
        end
        print(root.value)
    