local cache = {cd = 1}
local hit, miss = 0, 0
if cache.cd ~= nil then hit = 24 end
if cache.absent == nil then miss = 26 end
print(arg[1] and miss or hit)
