; => ((1 8 ()) () (0 5 ()) (0 3 ()) (5 10 ()) (0 0 ()))
; %b() on "x(a(b)c)y" -> "(a(b)c)" (Lua 1 8); %b() on "(a" -> nil; %b[] on "[[x]]"; %f[%a] on "THE (quick) fox"
(list (pat-find "x(a(b)c)y" "%b()" 0) (pat-find "(a" "%b()" 0) (pat-find "[[x]]" "%b[]" 0)
      (pat-find "THE (quick) fox" "%f[%a]%a+" 0) (pat-find "THE (quick) fox" "%f[%a]%a+" 3)
      (pat-find "hello" "%f[%l]" 0))
