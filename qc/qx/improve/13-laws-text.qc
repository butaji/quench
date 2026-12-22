; ---- laws over text (rows as in 10-laws.qc) ----
(define (TEXT-LAWS)
  (quote ((byte-len (tlen-from ?s 0) (%byte-len ?s) any)
          (byte-len (tlen ?s) (%byte-len ?s) any))))
