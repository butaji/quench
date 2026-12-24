(define (cheaper-of now was) (if (%eq? now was) was (if (cheaper? was now) now (if (%lt (ops-left now 0) (ops-left was 0)) (if (cheaper? now was) was now) was))))
