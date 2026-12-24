(define RX-JS-SPACE (quote (9 13 32 32 160 160 5760 5760 8192 8202 8232 8233 8239 8239 8287 8287 12288 12288 65279 65279)))
(define (rx-in-ranges? cp xs)
  (if (%null? xs) 0
      (if (%lt cp (%car xs)) 0
          (if (%le cp (%car (%cdr xs))) 1 (rx-in-ranges? cp (%cdr (%cdr xs)))))))
(define (js-blank? cp) (rx-in-ranges? cp RX-JS-SPACE))
