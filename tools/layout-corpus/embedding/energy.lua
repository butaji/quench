-- Sum of squared samples of a linear ramp.
local sample, length = tonumber(arg[1]), tonumber(arg[2])
local energy = 0
for i = 1, length do
    energy = energy + sample * sample
    sample = sample + 3
end
print(energy)
