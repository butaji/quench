-- Coroutines, compared with what Lua 5.4.6 printed (threads.txt).
local yield, wrap, create, resume, status = coroutine.yield, coroutine.wrap, coroutine.create, coroutine.resume, coroutine.status
do -- values both ways, and the states
  local co co = create(function(a, b)
    print(a, b, status(co), coroutine.isyieldable(), coroutine.running() == co, select(2, coroutine.running()))
    local c = yield(a + b) print(c)
    print(select("#", yield()), yield(nil, nil))
    return "end", 9
  end)
  print(status(co), type(co), tostring(co):sub(1, 7), math.type(co))
end
do
  local co = create(function(...) print(...) while true do print(yield(select("#", ...))) end end)
  print(resume(co)) print(resume(co, 1, nil, 3)) print(resume(co, nil, nil)) print(status(co), coroutine.close(co), status(co), resume(co))
end
do -- errors
  local co = create(function() error("x", 0) end) print(resume(co)) print(status(co), resume(co))
  co = create(function() error({7}) end) local ok, e = resume(co) print(ok, e[1], coroutine.close(co), coroutine.close(co))
  print(pcall(wrap(function() error("inner", 0) end)))
  local w = wrap(function() return 1 end) w() print(pcall(pcall, w))
  print(pcall(create, 1)) print(pcall(resume, {})) print(select(2, pcall(yield, 1)))
  co = create(function() return resume(co) end) print(resume(co))
  co = wrap(function() return pcall(pcall, co) end) print(co())
  print(select(2, pcall(function() coroutine.close(coroutine.running()) end)):match("cannot.*"))
end
do -- through pcall, metamethods, iterators, sort and gsub
  local co = wrap(function()
    print(pcall(function() yield(1) error("after", 0) end))
    local t = setmetatable({}, {__index = function(_, k) return yield(k) end, __add = function(a, b) return yield("add") end})
    print(t.name, t + 1)
    for v in function(_, i) return yield(i) end, nil, "it" do print(v) end
    -- As in Lua 5.4: nobody can wait in the functions that sort and gsub call.
    print(pcall(table.sort, {3, 1, 2}, function(a, b) yield("s") return a < b end))
    print(pcall(string.gsub, "abc", ".", function(c) return yield(c) end))
    return "done"
  end)
  print(co()) local v = co() local back = {name = "N", add = "A", it = "I", I = nil}
  while true do local a = v v = co(back[v]) if v == "done" then break end end
  print(v)
end
do -- a tree walked by nested ones
  local function tree(n) if n > 0 then return {l = tree(n - 1), v = n, r = tree(n - 1)} end end
  local function walk(t) if t then for v in wrap(function() walk(t.l) end) do yield(v) end yield(t.v) for v in wrap(function() walk(t.r) end) do yield(v) end end end
  local out = {} for v in wrap(function() walk(tree(6)) end) do out[#out + 1] = v end print(#out, table.concat(out, "", 1, 40))
end
do -- to be closed
  local function closing(n) return setmetatable({}, {__close = function(_, e) print("close", n, e) end}) end
  local co = create(function() local a <close> = closing("a") local b <close> = closing("b") yield(1) error("bad", 0) end)
  print(resume(co)) print(coroutine.close(co), status(co))
  co = create(function() local a <close> = closing("a") yield(1) error("bad", 0) end)
  print(resume(co)) print(resume(co)) print(coroutine.close(co)) print(coroutine.close(co))
  co = wrap(function() local a <close> = closing("w") error("bad", 0) end) print(pcall(co))
  local outer <close> = closing("outer")
  co = create(function() local a <close> = closing("a") yield(1) end) resume(co) print(resume(co)) print(coroutine.close(co))
end
do -- no end to it
  local function deep(n) return 1 + deep(n + 1) end
  local ok, e = resume(create(function() return deep(1) end)) print(ok, tostring(e):find("stack overflow") ~= nil)
  local function down(n) if n == 0 then yield("bottom") return 0 end return 1 + down(n - 1) end
  local co = create(down) print(resume(co, 10000)) print(resume(co))
end
do -- many at once, their values alive through collections, and those that nobody has any more
  local all, sum = {}, 0
  for i = 1, 3000 do all[i] = create(function(t) local own = {i} while true do t = {yield(own[1] + #t.s)} t = t[1] end end) end
  for round = 1, 4 do for i = 1, #all, round do local _, v = resume(all[i], {s = ("x"):rep(round)}) sum = sum + (v or 0) end end
  print(sum) all = nil
  local n = 0
  for i = 1, 100000 do local co = wrap(function(a) local t = {a} yield(t) return t end) n = n + co(i)[1] end print(n)
  local keyed = {} for i = 1, 50 do local co = create(print) keyed[co] = i keyed[i] = co end
  collectgarbage() local ok = 0 for i = 1, 50 do if keyed[keyed[i]] == i then ok = ok + 1 end end print(ok)
end
do -- producer, filter, consumer, hot enough to be compiled
  local function producer(n) return create(function() for i = 1, n do yield(i, i * 0.5) end end) end
  local function filter(p) return create(function() while true do local ok, i, x = resume(p) if not i then return end if i % 3 == 0 then yield(i .. "", x) end end end) end
  local p, count, sum, len = filter(producer(200000)), 0, 0.0, 0
  while true do local _, s, x = resume(p) if not s then break end count = count + 1 sum = sum + x len = len + #s end
  print(count, sum, len, status(p))
end
-- A coroutine that failed inside another one: the outer goes on and gives what it yields.
print(coroutine.resume(coroutine.create(function() print(coroutine.resume(coroutine.create(function() error("in", 0) end))); coroutine.yield("out") end)))
