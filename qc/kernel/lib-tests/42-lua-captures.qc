; => ((0 11 ((0 . 3) (6 . 11))) (0 2 ((0 . 2) (0 . 1) (1 . 2))) (2 4 ((2 . 3))) (2 4 (2 4)) (0 0 (0)) (0 6 ((0 . 3))) (1 2 ((1 . 2))) (0 0 (0)))
; "(%a+) = (%a+)" -> key value; nested "((a)(b))" numbered by open paren; (%a)%1 backref; "()ll()" position captures
(list (pat-find "key = value" "(%a+) = (%a+)" 0) (pat-find "ab" "((a)(b))" 0) (pat-find "hello aa" "(%a)%1" 0)
      (pat-find "hello" "()ll()" 0) (pat-find "hello" "()" 0) (pat-find "abcabc" "(abc)%1" 0)
      (pat-find "aXb" "(%u)" 0) (pat-find "xyz" "()" 0))
