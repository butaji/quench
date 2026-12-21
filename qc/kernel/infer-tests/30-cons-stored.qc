; :: int [0, 1] {State} | stored, local
(let ((a (%alloc 2)) (l (%cons a (quote (2))))) (%null? l))
