-- == and ~= against nil, booleans and strings compare by identity; computed strings are interned.
local vals = {nil, false, true, 0, 0.0, "red", ("re" .. "d"), string.rep("r", 1) .. "ed", 0 / 0, {}}
local out = {}
for i = 1, 10 do
  local v = vals[i]
  out[#out + 1] = (v == nil and "N" or "n") .. (v == false and "F" or "f") .. (v == true and "T" or "t")
    .. (v == "red" and "R" or "r") .. (v ~= "red" and "x" or "=") .. ("red" == v and "L" or "l")
end
print(table.concat(out, " "))
