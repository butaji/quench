; => ((XbXb . 2) (1 4 ()) (0 1 ()) (0 1 ()) (1 2 ()) () (1 1 ()) (0 0 ()))
; gsub copies the subject when nothing matches; a ^ not first in the pattern is literal; find with init
(list (pat-gsub "abab" "a" (fn (c) "X") -1)
      (pat-find "ab^c" "b^c" 0)
      (pat-find "b^c" "^b" 0)
      (pat-find "a" "a" 0)
      (pat-find "ab" "b" 1)
      (pat-find "x" "" 2)        ; init 3 > len+1: nil
      (pat-find "x" "" 1)        ; init 2 = len+1: empty match at the end
      (pat-find "" "" 0))
