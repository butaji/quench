for i=1,200000 do local c=coroutine.create(function() coroutine.yield() end) coroutine.resume(c) end print("ok")
