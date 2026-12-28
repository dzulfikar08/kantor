//! The user's own LaTeX commands in an equation: `\newcommand`,
//! `\renewcommand`, `\providecommand`, `\def` and `\DeclareMathOperator`
//! are taken out of the source and their uses replaced, before
//! [`crate::latex`] parses it. Definitions hold for the one equation they
//! are written in.

use crate::latex::Error;
use std::collections::HashMap;

/// A source character and where it stands in what was typed, so an error
/// inside a command points at its use.
type Tok = (char, usize);

/// Uses replaced in one equation at most: a command that uses itself
/// would never end.
const MAX_USES: usize = 2_000;
/// Characters an equation may grow to.
const MAX_LEN: usize = 200_000;

struct Macro {
    args: usize,
    /// The first argument is optional, with this value when left out.
    default: Option<Vec<char>>,
    body: Vec<char>,
}

/// `src` with its definitions taken out and their uses replaced.
pub(crate) fn expand(src: &str) -> Result<(Vec<char>, Vec<usize>), Error> {
    let toks: Vec<Tok> = src.chars().enumerate().map(|(i, c)| (c, i)).collect();
    let defines = ["command", "\\def", "\\DeclareMathOperator"];
    if !defines.iter().any(|d| src.contains(d)) {
        return Ok(toks.into_iter().unzip());
    }
    let end = toks.len();
    let mut x = Expander {
        t: toks,
        i: 0,
        end,
        macros: HashMap::new(),
    };
    Ok(x.run()?.into_iter().unzip())
}

struct Expander {
    t: Vec<Tok>,
    i: usize,
    /// Offset of the end of the typed source.
    end: usize,
    macros: HashMap<String, Macro>,
}

impl Expander {
    fn err<T>(&self, message: impl Into<String>) -> Result<T, Error> {
        Err(Error {
            message: message.into(),
            offset: self.t.get(self.i).map_or(self.end, |t| t.1),
        })
    }

    fn peek(&self) -> Option<char> {
        self.t.get(self.i).map(|t| t.0)
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += 1;
        }
    }

    /// The command name after a `\`: letters, or one other character.
    fn name(&mut self) -> String {
        let mut n = String::new();
        while let Some(c) = self.peek().filter(char::is_ascii_alphabetic) {
            n.push(c);
            self.i += 1;
        }
        if n.is_empty()
            && let Some(c) = self.peek()
        {
            n.push(c);
            self.i += 1;
        }
        n
    }

    fn run(&mut self) -> Result<Vec<Tok>, Error> {
        let mut out = Vec::new();
        let mut uses = 0;
        while let Some(&tok) = self.t.get(self.i) {
            if tok.0 == '%' {
                // A comment: nothing in it is a definition.
                while let Some(&t) = self.t.get(self.i) {
                    out.push(t);
                    self.i += 1;
                    if t.0 == '\n' {
                        break;
                    }
                }
                continue;
            }
            if tok.0 != '\\' {
                out.push(tok);
                self.i += 1;
                continue;
            }
            let start = self.i;
            self.i += 1;
            let name = self.name();
            match name.as_str() {
                "newcommand" | "renewcommand" | "providecommand" => {
                    self.star();
                    let (cmd, m) = self.newcommand()?;
                    if name == "providecommand" {
                        self.macros.entry(cmd).or_insert(m);
                    } else {
                        self.macros.insert(cmd, m);
                    }
                    self.skip_ws();
                }
                "def" => {
                    let (cmd, m) = self.def()?;
                    self.macros.insert(cmd, m);
                    self.skip_ws();
                }
                "DeclareMathOperator" => {
                    let star = self.star();
                    let cmd = self.defined_name()?;
                    let text = self.argument()?;
                    let mut body: Vec<char> = "\\operatorname".chars().collect();
                    if star {
                        body.push('*');
                    }
                    body.push('{');
                    body.extend(text);
                    body.push('}');
                    self.macros.insert(
                        cmd,
                        Macro {
                            args: 0,
                            default: None,
                            body,
                        },
                    );
                    self.skip_ws();
                }
                _ if self.macros.contains_key(&name) => {
                    uses += 1;
                    if uses > MAX_USES || self.t.len() > MAX_LEN {
                        self.i = start;
                        return self.err(format!("\\{name} never ends: it uses itself"));
                    }
                    let mut body = self.apply(&name)?;
                    keep_apart(&mut body, self.peek());
                    let at = tok.1;
                    self.t
                        .splice(start..self.i, body.into_iter().map(|c| (c, at)));
                    // Read again: the body may use other commands.
                    self.i = start;
                }
                _ => out.extend_from_slice(&self.t[start..self.i]),
            }
        }
        Ok(out)
    }

    fn star(&mut self) -> bool {
        let star = self.peek() == Some('*');
        if star {
            self.i += 1;
        }
        star
    }

    /// The command being defined: `{\name}` or `\name`.
    fn defined_name(&mut self) -> Result<String, Error> {
        self.skip_ws();
        let braced = self.peek() == Some('{');
        if braced {
            self.i += 1;
            self.skip_ws();
        }
        if self.peek() != Some('\\') {
            return self.err("a command name is needed here, such as \\R");
        }
        self.i += 1;
        let name = self.name();
        if name.is_empty() || matches!(name.as_str(), "\\" | "{" | "}" | "begin" | "end") {
            return self.err("this command can't be defined");
        }
        if braced {
            self.skip_ws();
            if self.peek() != Some('}') {
                return self.err("missing }");
            }
            self.i += 1;
        }
        Ok(name)
    }

    fn newcommand(&mut self) -> Result<(String, Macro), Error> {
        let name = self.defined_name()?;
        let mut args = 0;
        let mut default = None;
        if let Some(n) = self.bracket()? {
            let n: String = n.into_iter().collect();
            args = match n.trim().parse::<usize>() {
                Ok(n) if n <= 9 => n,
                _ => return self.err("the number of arguments must be 0 to 9"),
            };
            if args > 0 {
                default = self.bracket()?;
            }
        }
        let body = self.argument()?;
        Ok((
            name,
            Macro {
                args,
                default,
                body,
            },
        ))
    }

    /// `\def\name#1#2{…}` (parameters one after the other only).
    fn def(&mut self) -> Result<(String, Macro), Error> {
        let name = self.defined_name()?;
        let mut args = 0;
        self.skip_ws();
        while self.peek() == Some('#') {
            self.i += 1;
            args += 1;
            if self.peek().and_then(|c| c.to_digit(10)) != Some(args) {
                return self.err("parameters must be #1, #2… in order");
            }
            self.i += 1;
            self.skip_ws();
        }
        if self.peek() != Some('{') {
            return self.err("missing { after \\def");
        }
        let body = self.argument()?;
        Ok((
            name,
            Macro {
                args: args as usize,
                default: None,
                body,
            },
        ))
    }

    /// An optional `[…]`.
    fn bracket(&mut self) -> Result<Option<Vec<char>>, Error> {
        self.skip_ws();
        if self.peek() != Some('[') {
            return Ok(None);
        }
        self.i += 1;
        self.until(']').map(Some)
    }

    /// `{…}` without its braces, a command, or one character.
    fn argument(&mut self) -> Result<Vec<char>, Error> {
        self.skip_ws();
        match self.peek() {
            None | Some('}') => self.err("missing argument"),
            Some('{') => {
                self.i += 1;
                self.until('}')
            }
            Some('\\') => {
                self.i += 1;
                let mut v = vec!['\\'];
                v.extend(self.name().chars());
                Ok(v)
            }
            Some(c) => {
                self.i += 1;
                Ok(vec![c])
            }
        }
    }

    /// Everything up to `close` outside any braces, which is passed.
    fn until(&mut self, close: char) -> Result<Vec<char>, Error> {
        let mut v = Vec::new();
        let mut depth = 0usize;
        while let Some(c) = self.peek() {
            self.i += 1;
            if depth == 0 && c == close {
                return Ok(v);
            }
            v.push(c);
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                '\\' => {
                    if let Some(c) = self.peek() {
                        v.push(c);
                        self.i += 1;
                    }
                }
                _ => {}
            }
        }
        self.err(format!("missing {close}"))
    }

    /// The body of a use of `name`, its arguments read and put in.
    fn apply(&mut self, name: &str) -> Result<Vec<char>, Error> {
        let Some(m) = self.macros.get(name) else {
            return Ok(Vec::new());
        };
        let (n, default, body) = (m.args, m.default.clone(), m.body.clone());
        let mut args = Vec::with_capacity(n);
        if n > 0
            && let Some(d) = default
        {
            args.push(self.bracket()?.unwrap_or(d));
        }
        while args.len() < n {
            args.push(self.argument()?);
        }
        let mut out = Vec::with_capacity(body.len());
        let mut k = 0;
        while k < body.len() {
            let c = body[k];
            let next = body.get(k + 1).copied();
            k += 1;
            match (c, next) {
                // `\#` is the character.
                ('\\', Some(d)) => {
                    out.extend([c, d]);
                    k += 1;
                }
                ('#', Some('#')) => {
                    out.push('#');
                    k += 1;
                }
                ('#', Some(d)) if d.is_ascii_digit() => {
                    k += 1;
                    let i = d as usize - '0' as usize;
                    let Some(arg) = i.checked_sub(1).and_then(|i| args.get(i)) else {
                        return self.err(format!("\\{name} has no argument #{d}"));
                    };
                    keep_apart(&mut out, arg.first().copied());
                    out.extend(arg);
                    keep_apart(&mut out, body.get(k).copied());
                }
                _ => out.push(c),
            }
        }
        Ok(out)
    }
}

/// A space after a command word that a letter would otherwise join
/// (`\alpha` then `x`).
fn keep_apart(v: &mut Vec<char>, next: Option<char>) {
    if !next.is_some_and(|c| c.is_ascii_alphabetic()) {
        return;
    }
    let letters = v
        .iter()
        .rev()
        .take_while(|c| c.is_ascii_alphabetic())
        .count();
    if letters == 0 {
        return;
    }
    let slashes = v[..v.len() - letters]
        .iter()
        .rev()
        .take_while(|c| **c == '\\')
        .count();
    if slashes % 2 == 1 {
        v.push(' ');
    }
}
