(let ((BOX (%cons 5 0)) (G (list (fn (x) (%add x (%car BOX)))))) ((%car G) 1))
