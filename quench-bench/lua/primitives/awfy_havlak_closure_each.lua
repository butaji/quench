-- AWFY Havlak/DeltaBlue/CD primitive: iterate an array with a callback closure that captures a local accumulator.
local rounds = tonumber(arg and arg[1]) or 1000000
local items = {}
for i = 1, 16 do items[i] = i end
local function each(arr, fn)
    for i = 1, #arr do fn(arr[i]) end
end
local total = 0
for _ = 1, rounds do
    local acc = 0
    each(items, function (x) acc = acc + x end)
    total = (total + acc) % 1000000007
end
print(total)
