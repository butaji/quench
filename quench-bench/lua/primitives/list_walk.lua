local N = tonumber(arg and arg[1]) or 0
local head=nil for k=1,100 do head={v=k,next=head} end
local s=0 for i=1,math.floor(N/100) do local p=head while p do s=(s+p.v)%65536 p=p.next end end print(s)
