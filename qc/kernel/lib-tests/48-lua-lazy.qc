; => ((0 3 ((1 . 2))) (0 6 ((1 . 5))) (0 0 ()) () (1 4 ()) (0 2 ()) (0 1 ()) (0 3 ()) (1 1 ()) (0 0 ()))
; lazy "-" and greedy "*" with captures; "-" that matches empty; "?" optional; "*" at the end of the subject
(list (pat-find "<a><b>" "<(.-)>" 0) (pat-find "<a><b>" "<(.*)>" 0) (pat-find "aaa" "a-" 0)
      (pat-find "aaa" "a-b" 0) (pat-find "xaab" "a-b" 0) (pat-find "abc" "a?b" 0) (pat-find "bc" "a?b" 0)
      (pat-find "aaab" "a*" 0) (pat-find "x" "y*" 1) (pat-find "" "y*" 0))
