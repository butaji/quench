local function check(present)
    local item = {}
    if present then item.next = 0 end
    if item.next then print("present") else print("absent") end
end
check(false)
check(true)
