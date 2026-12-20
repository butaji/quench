-- => 42
local Base = {} Base.__index = Base
function Base.new(v) local o = {v = v} return setmetatable(o, Base) end
function Base:get() return self.v end
local b = Base.new(42) print(b:get())
