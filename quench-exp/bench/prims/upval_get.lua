-- awfy primitive: x = K inside a closure: a read of an upvalue (a file-level constant captured by a function)
local N = tonumber(arg and arg[1]) or 1000
local K = 7
local function run (n)
  local x
  for i = 1, n do
    x = K
  end
  return x
end
print(run(N))
