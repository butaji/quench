local function value()
    return "observed"
end

local function marker()
end

local function consume(word)
    print(word)
    return marker
end

local result = consume(value())
result()
