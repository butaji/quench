-- Exercise preloaded modules, forwarded calls, inherited methods and
-- mixed string/number keys through a small event dispatcher.
package.preload["events"] = function()
  local methods = {}
  function methods:on(topic, callback)
    local listeners = self[topic] or {}
    listeners[#listeners + 1] = callback
    self[topic] = listeners
  end
  function methods:emit(topic, message)
    local listeners = self[topic]
    if not listeners then return false end
    for _, callback in ipairs(listeners) do callback(message) end
    return true
  end
  return function()
    return setmetatable({}, {__index = methods})
  end
end

local function forward(bus, ...)
  return bus:emit(...)
end

local events = require("events")
local bus = events()
local counts = {}
for _, topic in ipairs({"open", 3, "close"}) do
  bus:on(topic, function(text)
    counts[topic] = (counts[topic] or 0) + #text
  end)
end
for round = 1, 20 do
  assert(forward(bus, "open", "start"))
  assert(not forward(bus, "missing", "ignored"))
  assert(forward(bus, 3, tostring(round)))
  assert(forward(bus, "close", "end"))
end
assert(events == require("events"))
print("characters: " .. (counts.open + counts[3] + counts.close))
