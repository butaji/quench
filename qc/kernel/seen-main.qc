(begin
  (more-room)
  (let ((args (rest-of (given-args))))
    (if (first-is? args MERGED) (runs-merged (word-at args 1) (rest-of (rest-of args))) (seen-each args))))
