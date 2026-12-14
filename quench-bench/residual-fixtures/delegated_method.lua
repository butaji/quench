local function ancestor()
    local methods = {}
    function methods:show()
        print(self.name)
    end
    return methods
end
local function child()
    local o = {}
    setmetatable(o, {__index = ancestor()})
    o.name = "inherited"
    return o
end
local obj = child()
obj:show()
