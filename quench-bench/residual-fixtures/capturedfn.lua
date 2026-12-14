local function callVia(callback)
    local function invoke()
        callback()
    end
    invoke()
end

local function line()
    print("called")
end

callVia(line)
