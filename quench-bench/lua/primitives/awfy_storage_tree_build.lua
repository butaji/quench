-- AWFY Storage primitive: recursive build of mixed tables (a hash field n plus four array slots), one leaf value per call.
local builds = tonumber(arg and arg[1]) or 200
local seed = 74755
local function rnd() seed = (seed * 1309 + 13849) % 65536 return seed end
local count = 0
local function build(depth)
    count = count + 1
    if depth == 1 then
        return {n = rnd() % 10 + 1}
    end
    local arr = {n = 4}
    for i = 1, 4 do arr[i] = build(depth - 1) end
    return arr
end
local last
for _ = 1, builds do
    count = 0
    last = build(7)
end
print(count, last.n)
