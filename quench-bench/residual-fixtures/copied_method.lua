local function create()
    local o = {}
    function o:print_name()
        print("direct")
    end
    return o
end
local obj = create()
obj:print_name()
