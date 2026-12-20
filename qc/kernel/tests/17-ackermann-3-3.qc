; => 61
(let ((ack (fn (m n) (if (%eq m 0) (%add n 1) (if (%eq n 0) (ack (%sub m 1) 1) (ack (%sub m 1) (ack m (%sub n 1)))))))) (ack 3 3))
