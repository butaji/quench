local function make()
  local n = 0
  return function(step)
    n = n + (step or 1)
    return n
  end
end
local a, b = make(), make()
print(a(), a(), a(5), b(), a())
