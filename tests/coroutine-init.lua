local main, ism = coroutine.running()
assert(main and ism)
local child = coroutine.create(function()
 local c,m = coroutine.running()
 assert(c ~= main and not m)
 return 7
end)
local ok,n = coroutine.resume(child)
assert(ok and n == 7)
assert(coroutine.running() == main)
-- A resumed coroutine must use the same parser and see the current globals.
local initial = arg
assert(type(initial) == "table")
local reader = coroutine.create(function()
 local read = assert(load("return arg"))
 coroutine.yield(read())
 local nested = coroutine.create(assert(load("return arg[1]")))
 local success, value = coroutine.resume(nested)
 assert(success)
 return value
end)
local first, seen = coroutine.resume(reader)
assert(first and seen == initial)
arg = {"resumed"}
local last, value = coroutine.resume(reader)
arg = initial
assert(last and value == "resumed")
print("coroutine ok")
