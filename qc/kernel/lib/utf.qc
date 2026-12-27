(define (utf8-more cp acc) (%cons (%or 128 (%and cp 63)) acc))
(define (utf8-push cp acc)
  (cond
    ((%lt cp 128) (%cons cp acc))
    ((%lt cp 2048) (utf8-more cp (%cons (%or 192 (%shr cp 6)) acc)))
    ((%lt cp 65536) (utf8-more cp (utf8-more (%shr cp 6) (%cons (%or 224 (%shr cp 12)) acc))))
    (else (utf8-more cp (utf8-more (%shr cp 6) (utf8-more (%shr cp 12) (%cons (%or 240 (%shr cp 18)) acc)))))))
(define (u16-surrogate? u) (within? u 55296 57343))
