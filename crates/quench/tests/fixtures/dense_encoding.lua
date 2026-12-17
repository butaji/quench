local values = {}
for i = 1, 300 do values[i] = i + 0.25 end
values[17], values[19] = 3.0, -0.0

local function check(expected)
    local hits = 0
    for i = 1, 30000 do
        local v = values[17]
        if math.type(v) == expected and 1 / values[19] < 0 then
            hits = hits + 1
        end
    end
    print(hits)
end

check("float")
values[17] = 3
check("integer")
values[17] = nil
check(nil)
