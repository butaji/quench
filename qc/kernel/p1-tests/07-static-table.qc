; => 3 9
(let ((table (quote ((1 2) (2 4) (3 6))))
      (look (fn (k t) (if (%eq k (%car (%car t))) (%car (%cdr (%car t))) (look k (%cdr t))))))
  (fn (x) (%add x (look 3 table))))
