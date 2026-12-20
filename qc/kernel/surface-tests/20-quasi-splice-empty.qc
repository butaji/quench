; => (a b 2 c)
(define none (list))
`(a ,@none b ,(+ 1 1) c)
