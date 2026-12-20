//! `qx repl [--lua]`: a line REPL. A QuenchCode entry may span lines until its parentheses
//! balance; a Lua line is tried as an expression first (`return LINE`), as lua.c does.

use std::io::{BufRead, IsTerminal, Write};

use super::TrustedVmRaw;
use ql::lua::load::load;
use ql::value::Value;
use ql::vm::Vm;

use super::session::Session;

const FLAG_LUA: &str = "--lua";
const PROMPT: &str = "> ";
const CONTINUE: &str = ">> ";

/// Parentheses opened and not yet closed in `text`, outside strings and `;` comments.
fn depth(text: &str) -> i32 {
    let (mut d, mut in_str, mut esc, mut comment) = (0, false, false, false);
    for c in text.chars() {
        match (c, in_str, comment) {
            ('\n', _, _) => comment = false,
            (_, _, true) => {}
            (_, true, _) if esc => esc = false,
            ('\\', true, _) => esc = true,
            ('"', _, _) => in_str = !in_str,
            (_, true, _) => {}
            (';', _, _) => comment = true,
            ('(', _, _) => d += 1,
            (')', _, _) => d -= 1,
            _ => {}
        }
    }
    d
}

fn prompt(text: &str) {
    if !std::io::stdin().is_terminal() {
        return;
    }
    print!("{}", if text.is_empty() { PROMPT } else { CONTINUE });
    let _ = std::io::stdout().flush();
}

/// The next entry from `lines`: one line for Lua, balanced lines for QuenchCode. `None` at end of input.
fn entry(lines: &mut impl Iterator<Item = String>, lua: bool) -> Option<String> {
    let mut text = String::new();
    loop {
        prompt(&text);
        text.push_str(&lines.next().or_else(|| (!text.is_empty()).then(String::new))?);
        text.push('\n');
        if lua || depth(&text) <= 0 {
            return Some(text);
        }
    }
}

fn eval_qc(s: &mut Session, src: &str) -> Result<Vec<Value>, String> {
    s.run_qc(src.as_bytes(), "repl")
}

/// A Lua line's results: as an expression, else as statements.
fn eval_lua(vm: &mut Vm, line: &str) -> Result<Vec<Value>, String> {
    let f = load(vm, format!("return {line}").as_bytes(), "=stdin").or_else(|_| load(vm, line.as_bytes(), "=stdin"));
    let f = f.map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned())?;
    vm.call(f, &[]).map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned())
}

pub fn command(args: &[String]) -> Result<(), String> {
    let lua = args.first().is_some_and(|a| a == FLAG_LUA);
    let mut s = if lua { Session::with_built_lua()? } else { Session::new()? };
    let mut lines = std::io::stdin().lock().lines().map_while(Result::ok);
    while let Some(text) = entry(&mut lines, lua) {
        let result = if lua { eval_lua(&mut s.vm, &text) } else { eval_qc(&mut s, &text) };
        s.vm.flush();
        match result {
            Ok(values) => values.iter().filter(|&&v| v != Value::NIL).for_each(|&v| println!("{}", s.show(v))),
            Err(e) => eprintln!("{e}"),
        }
    }
    Ok(())
}
