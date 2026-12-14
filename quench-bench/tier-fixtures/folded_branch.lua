local t = { next = nil }
if t.next then print("unexpected") else print("absent") end
if not t.next then print("empty") else print("unexpected") end
