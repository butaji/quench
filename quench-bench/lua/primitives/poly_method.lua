local N = tonumber(arg and arg[1]) or 0
local function class() local C={} C.__index=C return C end
local A,B,Cc,D=class(),class(),class(),class()
function A:run() return self.v+1 end function B:run() return self.v+2 end function Cc:run() return self.v+3 end function D:run() return self.v+4 end
local os={setmetatable({v=1},A),setmetatable({v=2},B),setmetatable({v=3},Cc),setmetatable({v=4},D)}
local s=0 for i=1,N do s=(s+os[i%4+1]:run())%65536 end print(s)
