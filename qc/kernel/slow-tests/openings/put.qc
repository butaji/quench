(define (put! c i v) (%poke (%add (%addr c) (%shl i 3)) v))
