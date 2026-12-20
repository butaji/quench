; => 500500
(let loop ((i 1) (acc 0))
  (if (> i 1000) acc (loop (+ i 1) (+ acc i))))
