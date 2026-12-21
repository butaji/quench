; => 65535
(let ((hanoi (fn (n a b c)
               (if (%eq n 0)
                   0
                   (%add (%add (hanoi (%sub n 1) a c b) 1)
                         (hanoi (%sub n 1) b a c))))))
  (hanoi 16 1 2 3))
