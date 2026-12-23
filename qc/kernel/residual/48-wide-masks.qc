(define (parts x) (let* ((b (%fbits x)) (fr (%and b 4503599627370495))) (list (%and (%shr b 52) 2047) (%or fr 4503599627370496) (%xor fr 4503599627370496) (%or (%and b 255) 140737488355328) (%xor (%and b 7) -1))))
(list (parts 1.0) (parts 3.0))
