; => 5 15
(let ((build (fn (n) (if (%eq n 0) (quote ()) (%cons n (build (%sub n 1))))))
      (sum (fn (xs) (if (%null? xs) 0 (%add (%car xs) (sum (%cdr xs)))))))
  (fn (x) (sum (build x))))
