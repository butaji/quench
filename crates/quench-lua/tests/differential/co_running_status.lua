
        local main_co, is_main = coroutine.running()
        local co = coroutine.create(function()
            local cur, m = coroutine.running()
            print("inside", type(cur), m, coroutine.status(main_co))
            error("co_fail", 0)
        end)
        print("main", type(main_co), is_main, coroutine.status(co))
        local ok, err = coroutine.resume(co)
        print(ok, err, coroutine.status(co))
    