--@license

local permute = {} do
setmetatable(permute, {__index = require'benchmark'})

function permute:benchmark ()
    local size = 6 * self.scale
    self.count = 0
    self.v = {}
    for i = 1, size do
        self.v[i] = 0
    end
    self:permute(size)
    return self.count
end

function permute:verify_result (result)
    return 8660 == result
end

function permute:permute (n)
    self.count = self.count + 1
    if n ~= 0 then
        local n1 = n - 1
        self:permute(n1)
        for i = n, 1, -1 do
            self:swap(n, i)
            self:permute(n1)
            self:swap(n, i)
        end
    end
end

function permute:swap (i, j)
    local tmp = self.v[i]
    self.v[i] = self.v[j]
    self.v[j] = tmp
end

end -- object permute

return permute
