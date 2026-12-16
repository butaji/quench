-- AWFY Mandelbrot primitive: complex escape-time iteration in plain float locals, no tables in the loop.
local size = tonumber(arg and arg[1]) or 1000
local count = 0
for y = 0, size - 1 do
    local ci = 2.0 * y / size - 1.0
    for x = 0, size - 1 do
        local cr = 2.0 * x / size - 1.5
        local zr, zi = 0.0, 0.0
        local escaped = false
        for _ = 1, 50 do
            local zr2 = zr * zr
            local zi2 = zi * zi
            if zr2 + zi2 > 4.0 then escaped = true break end
            zi = 2.0 * zr * zi + ci
            zr = zr2 - zi2 + cr
        end
        if not escaped then count = count + 1 end
    end
end
print(count)
