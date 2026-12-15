// forms: Specialized
// ASCII concatenation builds short results inline and longer ones in one buffer.

      const out = [];
      for (let n = 18; n <= 26; n++) {
        const a = "x".repeat(n - 4), s = `${a}${n}`;
        out.push(s.length, s.slice(-3), s === "x".repeat(n - 4) + String(n), (a + "é").length, `${a}é${n}`.charCodeAt(n - 4));
      }
      const parts = ["ab", "", "cd", "efghijklmnopqrstuvwxyz0123"]; let joined = "";
      for (const p of parts) joined = `${joined}${p}`;
      out.push(joined, joined.length, `${1}${2}${3}`, `${""}`, `${"a".repeat(22)}`.length, `${"a".repeat(23)}`.length);
      print(out.join("|"));
    
// expect: 16|x18|true|15|233|17|x19|true|16|233|18|x20|true|17|233|19|x21|true|18|233|20|x22|true|19|233|21|x23|true|20|233|22|x24|true|21|233|23|x25|true|22|233|24|x26|true|23|233|abcdefghijklmnopqrstuvwxyz0123|30|123||22|23
