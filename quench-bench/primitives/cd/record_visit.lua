local n = arg[1] and 26 or 24
local aircraft = {callsign = n}
local function consume(a) return a.callsign end
local function run(a)
    local frame = {a}
    return consume(frame[1])
end
print(run(aircraft))
