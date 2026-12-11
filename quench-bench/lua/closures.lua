-- Closures, counters and higher-order function calls.
local function make_counter(start, step)
  local value = start
  return function()
    value = value + step
    return value
  end
end

local function map(f, t)
  local out = {}
  for i = 1, #t do
    out[i] = f(t[i])
  end
  return out
end

local function filter(pred, t)
  local out = {}
  for i = 1, #t do
    if pred(t[i]) then
      out[#out + 1] = t[i]
    end
  end
  return out
end

local function reduce(f, init, t)
  local acc = init
  for i = 1, #t do
    acc = f(acc, t[i])
  end
  return acc
end

local function compose(f, g)
  return function(...)
    return f(g(...))
  end
end

-- Many independent counters, each with its own captured state.
local counters = {}
for i = 1, 100 do
  counters[i] = make_counter(i, i % 5 + 1)
end
local counter_sum = 0
for _ = 1, 90000 do
  for i = 1, #counters do
    counter_sum = (counter_sum + counters[i]()) % 1000000007
  end
end
print("counter sum: " .. counter_sum)

-- Higher-order pipeline over a generated array.
local data = {}
for i = 1, 300000 do
  data[i] = i
end
local squares = map(function(x) return (x * x) % 1009 end, data)
local evens = filter(function(x) return x % 2 == 0 end, squares)
local total = reduce(function(a, b) return a + b end, 0, evens)
print("evens: " .. #evens .. ", total: " .. total)

-- Composition with varargs.
local add_then_double = compose(function(x) return x * 2 end, function(a, b) return a + b end)
local acc = 0
for i = 1, 300000 do
  acc = (acc + add_then_double(i, 3)) % 1000000007
end
print("compose total: " .. acc)
