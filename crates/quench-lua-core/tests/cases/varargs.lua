local function count(...) return select('#', ...) end
local function pass(...) return ... end
local function first(a, ...) return a, ... end
print(count(), count(nil), count(1, nil, 3))
print(pass(1, 2, 3))
print(first(9, 8, 7))
local t = {...}
print(#t)
local function sum(...)
  local s = 0
  for _, v in ipairs({...}) do s = s + v end
  return s
end
print(sum(1, 2, 3, 4))
print(select(2, 'a', 'b', 'c'))
print(select(-1, 'a', 'b', 'c'))
