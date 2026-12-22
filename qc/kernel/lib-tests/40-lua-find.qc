; => ((4 7 ()) (2 4 ()) (0 1 ()) () (4 5 ()) () (0 0 ()) (4 7 ()) (4 7 ((4 . 7))) (2 3 ()) (3 4 ()) () (0 1 ()) (1 2 ()) (2 3 ()) (1 2 ()) (0 2 ()) (0 0 ()))
; 0-based raw cores; Lua prints 1-based inclusive: find("hello world","o w") -> 5 7; find("hello","l+") -> 3 4;
; find("hello","^l",3) -> 3 3; find("hello","l",4) -> 4 4; find("x","%a",3) -> nil (init past len+1)
(list (pat-find "hello world" "o w" 0) (pat-find "hello" "l+" 0) (pat-find "hello" "^h" 0) (pat-find "hello" "^e" 0)
      (pat-find "hello" "o$" 0) (pat-find "hello" "l$" 0) (pat-find "hello" "" 0)
      (pat-find "abc 123 45" "%d+" 0) (pat-find "abc 123 45" "(%d+)" 0)
      (pat-find "hello" "^l" 2) (pat-find "hello" "l" 3) (pat-find "x" "%a" 2)
      (pat-find "a.b" "." 0) (pat-find "a.b" "%." 0) (pat-find "50%" "%%" 0) (pat-find "a-b" "%-" 0)
      (pat-find "ac" "ab?c" 0) (pat-find "" "x*" 0))
