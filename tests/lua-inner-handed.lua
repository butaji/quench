require "tests.lib.rest" -- A function made inside a function that calls itself, and handed over in both arms of a test, keeps its definition.
local count = 0
local function stack(n)
  if n > 0 then return stack(n - 1) + 1
  else
    local ok, e = pcall(function() count = count + 1; stack(1000) end)
    if not ok then error(e, 0) end
  end
end
local ok, err = pcall(stack, 1000)
print(ok, err)
assert(not ok and count > 1 and string.find(err, "stack overflow"))
