; => ((error . invalid pattern capture) (error . unfinished capture) (error . malformed pattern (ends with '%')) (error . malformed pattern (missing ']')) (error . malformed pattern (missing arguments to '%b')) (error . missing '[' after '%f' in pattern) (error . invalid capture index %1) (error . invalid capture index %2) (error . malformed pattern (ends with '%')))
; Lua 5.4 messages from lstrlib.c, raised when a pattern is compiled or matched
(list (pat-find "x" "a)" 0) (pat-find "x" "(a" 0) (pat-find "x" "%" 0) (pat-find "x" "[a" 0)
      (pat-find "x" "%b" 0) (pat-find "x" "%f" 0) (pat-find "x" "%1" 0) (pat-find "xx" "(x)%2" 0)
      (pat-find "x" "[a%" 0))
