local N=5000 for i=1,N do local c=coroutine.create(function() coroutine.yield() end) coroutine.resume(c) end print("ok")
