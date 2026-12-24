(let ((s (%symcat (quote ab) (quote c))) (at (fn (s) (%add (%addr s) (%add (%mul STR-HASH WORD-BYTES) 7)))))
  (let ((h (%hash s)))
    (let ((p (%write 1 (at s) 1)))
      (%cons (%eq (%hash s) h) (%cons (%eq (%hash s) (%hash (quote abc))) (%cons (%eq? s (quote abc)) (%cons (%read 1 (at (%slice s 0 2))) (quote ()))))))))
