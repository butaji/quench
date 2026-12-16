-- AWFY Bounce primitive: sweep an array of records, read and write fields, branch on clamps.
local sweeps = tonumber(arg and arg[1]) or 100000
local seed = 74755
local function rnd() seed = (seed * 1309 + 13849) % 65536 return seed end
local balls = {}
for i = 1, 100 do
    balls[i] = {x = rnd() % 500, y = rnd() % 500, xv = rnd() % 300 - 150, yv = rnd() % 300 - 150}
end
local bounces = 0
for _ = 1, sweeps do
    for i = 1, #balls do
        local b = balls[i]
        local x, y = b.x + b.xv, b.y + b.yv
        if x > 500 then x = 500; b.xv = -b.xv; bounces = bounces + 1 end
        if x < 0 then x = 0; b.xv = -b.xv; bounces = bounces + 1 end
        if y > 500 then y = 500; b.yv = -b.yv; bounces = bounces + 1 end
        if y < 0 then y = 0; b.yv = -b.yv; bounces = bounces + 1 end
        b.x, b.y = x, y
    end
end
print(bounces)
