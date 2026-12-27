require "tests.lib.rest" local n = 0
local t = setmetatable({}, {__index = function(_, key)
    n = n + 1
    return key .. "?"
end})
local function read(o) return o.x end
assert(read(t) == "x?" and read(t) == "x?" and n == 2)
t.x = false
assert(read(t) == false and n == 2)
t.x = 42
assert(read(t) == 42)
t.x = nil
assert(read(t) == "x?" and n == 3)
local a = {x = 3}
local b = setmetatable({y = 4}, {__index = {x = 9}})
for i = 1, 100 do
    assert(read(a) == 3 and read(b) == 9 and read({}) == nil)
end
setmetatable(b, {__index = {x = 11}})
assert(read(b) == 11)
print("field checks passed")
do
    local Base = {}
    Base.__index = Base
    function Base.new(v) return setmetatable({value = v, link = 1}, Base) end
    local Sub = setmetatable({}, {__index = Base})
    Sub.__index = Sub

    local function make(meta, i)
      local o = {value = i, link = i}
      o.link = nil
      return setmetatable(o, meta)
    end

    local function read(o) return o.link end
    local function write(o, v) o.link = v return rawget(o, "link") end
    local function clear(o) o.link = nil end

    local function count(objects, rounds)
      local seen = 0
      for i = 1, rounds do
        local o = objects[i % #objects + 1]
        clear(o)
        if read(o) == nil then seen = seen + 1 end
        if write(o, i) == i then seen = seen + 1 end
        clear(o)
      end
      return seen
    end

    local plain, classed, deep = make(nil, 1), make(Base, 2), make(Sub, 3)
    print(count({plain}, 60000), count({classed}, 60000), count({deep}, 60000))
    print(count({plain, classed, deep}, 60000))

    Base.link = "from the class"
    print(read(plain), read(classed), read(deep))
    Base.link = nil
    print(read(plain), read(classed), read(deep))

    local log = {}
    Base.__newindex = function(t, k, v) log[#log + 1] = k .. "=" .. tostring(v) end
    print(write(plain, 7), write(classed, 8), write(deep, 9))
    clear(deep)
    print(table.concat(log, " "), read(classed))
    Sub.__newindex = function(t, k, v) rawset(t, k, v * 2) end
    print(write(deep, 21), read(deep))

    setmetatable(plain, {__index = function(t, k) return k .. "!" end, __newindex = log})
    clear(plain)
    print(read(plain), write(plain, 5), log.link)
    print(pcall(read, nil))
    print(pcall(write, 5, 5))
end
