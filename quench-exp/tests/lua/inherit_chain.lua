local Shape = {}
Shape.__index = Shape
function Shape.new(name) local o = setmetatable({}, Shape); o.name = name; return o end
function Shape:area() return 0 end
function Shape:describe() return self.name .. " area " .. self:area() end
local Rect = setmetatable({}, {__index = Shape})
Rect.__index = Rect
function Rect.new(w, h) local o = Shape.new("rect"); o.w = w; o.h = h; return setmetatable(o, Rect) end
function Rect:area() return self.w * self.h end
local Square = setmetatable({}, {__index = Rect})
Square.__index = Square
function Square.new(s) local o = Rect.new(s, s); o.name = "square"; return setmetatable(o, Square) end
print(Shape.new("blob"):describe(), Rect.new(2, 3):describe(), Square.new(4):describe())
print(getmetatable(Square.new(1)) == Square, Square.describe == Shape.describe)
