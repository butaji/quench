-- Layout corpus: mix interleaved samples, then mute one output channel.
-- Exercises numeric conversion, inherited defaults and indexed operations.
local defaults = { channels = 2, gain = 0.5 }
local function mixer(options)
  local config = setmetatable(options, { __index = defaults })
  local width = config.channels
  local size = tonumber(config.frames) * width
  local samples = {}
  for i = 1, size do samples[i] = 0 end

  local function mix(input)
    for i = 1, size do
      samples[i] = samples[i] + input[i] * config.gain
    end
  end
  return { mix = mix, samples = samples, channels = width }
end

local function mute(samples, width, channel)
  local size = #samples
  local cursor = channel
  while cursor < size do
    samples[cursor + 1] = 0
    cursor = cursor + width
  end
end

local output = mixer({ frames = "128" })
local track = {}
for i = 1, #output.samples do track[i] = i % 16 - 8 end
output.mix(track)
mute(output.samples, output.channels, 0)
local energy = 0
for i = 1, #output.samples do
  local sample = output.samples[i]
  energy = energy + sample * sample
end
print(math.floor(energy))

-- Count clipped samples and the longest run. A final zero closes any
-- run still open at the end of the buffer.
local function clipping(samples, limit)
  local start, total, longest = nil, 0, 0
  local i, n = 1, #samples + 1
  while i <= n do
    local peak = samples[i] or 0
    if peak < 0 then peak = -peak end
    if peak >= limit then
      if not start then start = i end
    elseif start then
      local length = i - start
      if longest < length then longest = length end
      total = total + length
      start = nil
    end
    i = i + 1
  end
  return total, longest
end
print(clipping(output.samples, 3))
