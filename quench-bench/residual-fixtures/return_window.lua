local function produce(n)
    return n, 12, "discarded"
end

local function forward()
    return produce(7)
end

local first, second = forward()
if first + second == 19 then
    print("pair")
else
    print("wrong")
end
