for (const input of ["", "abc", "ab".repeat(64), "a".repeat(129)]) {
  for (const needle of ["", "a", "aa", "ab", "x"]) {
    for (const replacement of ["", "Z", "xy", "$&!"]) {
      console.log(input.replace(needle, replacement));
      console.log(input.replaceAll(needle, replacement));
    }
  }
}
