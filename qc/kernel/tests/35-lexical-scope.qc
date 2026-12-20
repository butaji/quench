; => 1
(let ((x 1) (f (fn () x))) (let ((x 2)) (f)))
