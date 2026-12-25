-- The first run of the Lua image: what a small program uses lies together in the image (qc/kernel/heap.qc). Its text is dropped.
local Shape = {}; Shape.__index = Shape
function Shape.new(side) return setmetatable({ side = side }, Shape) end
function Shape:area() return self.side ^ 2 end
local rows, out = {}, {}
for i = 3, 1, -1 do rows[#rows + 1] = Shape.new(i) end
table.sort(rows, function(a, b) return a:area() < b:area() end)
for i, r in ipairs(rows) do out[#out + 1] = string.format("%d %.2f %s", i, r:area(), tostring(r.side)) end
for w, n in ("tea=2 coffee=3"):gmatch("(%w+)=(%d+)") do out[w] = tonumber(n) + 1 end
local ok, why = pcall(function() error({ code = 1 }) end)
local co = coroutine.wrap(function(a) for i = a, 3 do coroutine.yield(i) end end)
print(table.concat(out, "\n"), ok, type(why), co(1), select("#", 1, 2), math.floor(2.5) // 1, 7 % 3, 1 << 4, ("x"):rep(3):upper(), #arg, next(out) ~= nil)
io.write(("a-b"):gsub("-", "+"), "\n")
