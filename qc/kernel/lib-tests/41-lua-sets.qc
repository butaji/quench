; => ((3 4 ()) (2 10 ()) (2 4 ()) (2 7 ()) (1 2 ()) (1 3 ()) (2 6 ()) (2 3 ()) (1 3 ()) (2 3 ()) (2 3 ()) () (2 5 ()) (1 2 ()) (1 2 ()) (1 2 ()) () ())
; classes and sets: %u, [%a_][%w_]*, [^%s]+, [a-c]+, []], [^]], %x, %p, %g, %A, [0-9], %-, [%^], [^x], %l, %s
(list (pat-find "a1 B_" "%u" 0) (pat-find "  foo_bar1 " "[%a_][%w_]*" 0) (pat-find "  ab cd" "[^%s]+" 0)
      (pat-find "xxabcabzz" "[a-c]+" 0) (pat-find "a]b" "[]]" 0) (pat-find "]ab]" "[^]]+" 0)
      (pat-find "zz0fA9g" "%x+" 0) (pat-find "ab,c" "%p" 0) (pat-find " ab " "%g+" 0)
      (pat-find "ab1" "[%A]" 0) (pat-find "ab1" "%A" 0) (pat-find "" "." 0) (pat-find "ab123" "[0-9]+" 0)
      (pat-find "x-y" "[%-]" 0) (pat-find "a^b" "[%^]" 0) (pat-find "x^" "[^x]" 0)
      (pat-find "A1" "%l" 0) (pat-find "tab" "%s" 0))
