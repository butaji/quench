-- The owner and its closures share one mutable binding per activation.
local function make(left, step, right)
    local function read()
        return left, right
    end
    local function add(n)
        left = left + n
        return read()
    end
    left = left + step
    return read, add
end
local a, add = make(2, 3, 9)
local b, inc = make(20, 7)
print(a())
print(inc(4))
print(add(2))
print(b())
print(a())

-- A closure made inside a loop keeps the shared parameter and a distinct index.
local function steps(seed)
    local saved = {}
    for i = 1, 3 do
        saved[i] = function()
            seed = seed + i
            return seed
        end
    end
    return saved
end
local saved = steps(10)
print(saved[3](), saved[1](), saved[2]())

local function rest(x, ...)
    local function read() return x end
    return read(), ...
end
print(rest(4, 5, 6))
