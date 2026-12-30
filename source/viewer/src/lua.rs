// lua.rs - reads one Lua 5.1 file to its end: the first mistake, and the names it uses; the same as the class Lua of check_package.py
use crate::check::shown;
use crate::rules::{KEYWORDS, MAX_LEVELS, MAX_LOCALS, MAX_OUTER};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub struct LuaError {
    pub line: usize,
    pub text: String,
}

/// A word of the file. `kind` is "name", "string", "number", "eof", or the word or sign itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: String,
    pub value: String,
    pub line: usize,
}

/// Longest first; != & | << >> are not in standard Lua 5.1, the radio's Lua has them.
const SIGNS: [&str; 31] = [
    "...", "..", "==", "~=", "!=", "<=", ">=", "<<", ">>", "-", "+", "*", "/", "%", "^", "#", "<", ">", "=", "(", ")", "{", "}", "[", "]", ";", ":", ",", ".", "&", "|",
];

/// How strongly an operator holds what is left and right of it, as in Lua 5.1.
fn power(kind: &str) -> Option<(usize, usize)> {
    Some(match kind {
        "or" => (1, 1),
        "and" => (2, 2),
        "<" | ">" | "<=" | ">=" | "~=" | "!=" | "==" | "|" | "&" | "<<" | ">>" => (3, 3),
        ".." => (5, 4),
        "+" | "-" => (6, 6),
        "*" | "/" | "%" => (7, 7),
        "^" => (10, 9),
        _ => return None,
    })
}

type Result<T> = std::result::Result<T, LuaError>;

fn fault<T>(line: usize, text: String) -> Result<T> {
    Err(LuaError { line, text })
}

/// The number of "=" when a "[[" or "[==[" begins at `at`.
fn long_start(t: &[char], at: usize) -> Option<usize> {
    if t.get(at) != Some(&'[') {
        return None;
    }
    let level = t[at + 1..].iter().take_while(|c| **c == '=').count();
    (t.get(at + 1 + level) == Some(&'[')).then_some(level)
}

/// Where the text or comment that begins with [[ or [=[ ends; `from` is behind its beginning.
fn long_end(t: &[char], from: usize, level: usize, line: usize, what: &str) -> Result<usize> {
    let marks = "=".repeat(level);
    let close: Vec<char> = format!("]{marks}]").chars().collect();
    let Some(end) = (from..=t.len().saturating_sub(close.len())).find(|i| t[*i..].starts_with(&close)) else {
        return fault(line, format!("the {what} that begins here with [{marks}[ has no end. Add ]{marks}]."));
    };
    if level == 0 && t[from..end].windows(2).any(|w| w == ['[', '[']) {
        return fault(line, format!("the {what} that begins here with [[ holds another [[. Write [=[ and ]=] around it."));
    }
    Ok(end)
}

fn is_letter(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

/// The end of the number that begins at `at`.
fn number_end(t: &[char], at: usize) -> usize {
    let digits = |mut i: usize| {
        while t.get(i).is_some_and(|c| c.is_ascii_digit()) {
            i += 1;
        }
        i
    };
    if t[at] == '0' && matches!(t.get(at + 1), Some('x' | 'X')) && t.get(at + 2).is_some_and(|c| c.is_ascii_hexdigit()) {
        return (at + 2..).find(|i| !t.get(*i).is_some_and(|c| c.is_ascii_hexdigit())).unwrap();
    }
    let mut end = digits(at);
    if t.get(end) == Some(&'.') {
        end = digits(end + 1);
    }
    if matches!(t.get(end), Some('e' | 'E')) {
        let sign = end + 1 + usize::from(matches!(t.get(end + 1), Some('+' | '-')));
        if t.get(sign).is_some_and(|c| c.is_ascii_digit()) {
            end = digits(sign);
        }
    }
    end
}

/// The words of the file.
pub fn split(text: &str) -> Result<Vec<Token>> {
    let t: Vec<char> = text.chars().collect();
    let size = t.len();
    let mut out = Vec::new();
    let mut push = |kind: &str, value: String, line: usize| out.push(Token { kind: kind.to_string(), value, line });
    let lines = |from: usize, to: usize| t[from..to].iter().filter(|c| **c == '\n').count();
    let (mut at, mut line) = (0, 1);
    if t.first() == Some(&'#') {
        // the first line may be a comment that begins with #
        at = t.iter().position(|c| *c == '\n').unwrap_or(size);
    }
    while at < size {
        let c = t[at];
        if c == '\n' {
            line += 1;
            at += 1;
        } else if matches!(c, ' ' | '\t' | '\r' | '\x0c' | '\x0b') {
            at += 1;
        } else if c == '-' && t.get(at + 1) == Some(&'-') {
            if let Some(level) = long_start(&t, at + 2) {
                let end = long_end(&t, at + 4 + level, level, line, "comment")?;
                line += lines(at, end);
                at = end + level + 2;
            } else {
                at = (at..size).find(|i| t[*i] == '\n').unwrap_or(size);
            }
        } else if c == '"' || c == '\'' {
            let mut end = at + 1;
            while end < size && t[end] != c && t[end] != '\n' {
                end += if t[end..].starts_with(&['\\', '\r', '\n']) { 3 } else if t[end] == '\\' { 2 } else { 1 };
            }
            if end >= size || t[end] != c {
                return fault(line, format!("the text that begins here with {c} has no closing {c}."));
            }
            let mut i = at + 1;
            while i < end {
                if t[i] != '\\' {
                    i += 1;
                    continue;
                }
                let digits: String = t[i + 1..end].iter().take(3).take_while(|c| c.is_ascii_digit()).collect();
                if digits.parse::<u32>().is_ok_and(|n| n > 255) {
                    return fault(line, format!("\\{digits} is not a character. The highest number is 255."));
                }
                i += 1 + digits.len().max(1);
            }
            push("string", t[at + 1..end].iter().collect(), line);
            line += lines(at, end);
            at = end + 1;
        } else if let Some(level) = long_start(&t, at) {
            let from = at + 2 + level;
            let end = long_end(&t, from, level, line, "text")?;
            push("string", t[from..end].iter().collect(), line);
            line += lines(at, end);
            at = end + level + 2;
        } else if c.is_ascii_digit() || c == '.' && t.get(at + 1).is_some_and(|c| c.is_ascii_digit()) {
            let end = number_end(&t, at);
            if t.get(end).is_some_and(|c| c.is_alphanumeric() || *c == '_' || *c == '.') {
                let word: String = t[at..].iter().take_while(|c| c.is_alphanumeric() || **c == '_' || **c == '.').collect();
                return fault(line, format!("\"{word}\" is not a valid number."));
            }
            push("number", t[at..end].iter().collect(), line);
            at = end;
        } else if is_letter(c) {
            let end = (at..size).find(|i| !is_letter(t[*i]) && !t[*i].is_ascii_digit()).unwrap_or(size);
            let word: String = t[at..end].iter().collect();
            let kind = if KEYWORDS.contains(&word.as_str()) { word.clone() } else { "name".to_string() };
            push(&kind, word, line);
            at = end;
        } else {
            let here: String = t[at..size.min(at + 3)].iter().collect();
            let Some(sign) = SIGNS.iter().find(|s| here.starts_with(**s)) else {
                return fault(line, format!("the character \"{}\" is not allowed here.", shown(&c.to_string())));
            };
            push(sign, sign.to_string(), line);
            at += sign.len();
        }
    }
    push("eof", String::new(), line);
    Ok(out)
}

/// What a value is that a statement begins with.
#[derive(Debug, Clone, PartialEq)]
enum What {
    Name(String),
    Field,
    Call,
    Group,
}

/// What closes something: the word and its line.
type Opened = (String, usize);

pub struct Lua {
    /// (name read above module(...) that is not local, line)
    pub before: Vec<(String, usize)>,
    /// (global name called or looked into after module(...), line, inside a function)
    pub read: Vec<(String, usize, bool)>,
    /// global names set anywhere
    pub written: HashSet<String>,
    /// name of a function of the file: (line, the words of its body)
    pub functions: HashMap<String, (usize, Vec<String>)>,
    /// whether a line oo.class(_M, ...) is there
    pub has_class: bool,
    pub module_line: Option<usize>,
    /// names come from elsewhere: package.seeall, or a class made from another applet's
    pub other_names: bool,
    pub tokens: Vec<Token>,
    at: usize,
    /// for each open block: its function's level, {local name: its number}
    scopes: Vec<(usize, HashMap<String, usize>)>,
    /// for each open function: does it take "..."
    dots: Vec<bool>,
    loops: Vec<usize>,
    /// for each open function: its local names at this place
    locals: Vec<usize>,
    /// for each open function: the local names of outer functions that it uses
    outer: Vec<HashSet<usize>>,
    count: usize,
    depth: usize,
}

const ENDS: [&str; 5] = ["eof", "end", "else", "elseif", "until"];

impl Lua {
    pub fn read(text: &str) -> Result<Lua> {
        let mut lua = Lua {
            before: Vec::new(),
            read: Vec::new(),
            written: HashSet::new(),
            functions: HashMap::new(),
            has_class: false,
            module_line: None,
            other_names: false,
            tokens: split(text)?,
            at: 0,
            scopes: vec![(0, HashMap::new())],
            dots: vec![true],
            loops: vec![0],
            locals: vec![0],
            outer: vec![HashSet::new()],
            count: 0,
            depth: 0,
        };
        lua.block()?;
        if lua.kind() != "eof" {
            return lua.fail(format!("{} is not expected here", lua.found()));
        }
        Ok(lua)
    }

    fn kind(&self) -> &str {
        &self.tokens[self.at].kind
    }

    fn is(&self, kinds: &[&str]) -> bool {
        kinds.contains(&self.kind())
    }

    fn line(&self) -> usize {
        self.tokens[self.at].line
    }

    fn found(&self) -> String {
        if self.kind() == "eof" {
            "the end of the file".to_string()
        } else {
            format!("\"{}\"", shown(&self.tokens[self.at].value))
        }
    }

    fn fail<T>(&self, mut text: String) -> Result<T> {
        if self.at > 0 {
            let before = &self.tokens[self.at - 1];
            let string = before.kind == "string" || self.kind() == "string";
            if string && (before.kind == "string" || before.kind == "name") && before.line == self.line() {
                text += ". For a quotation mark inside a text write \\\"";
            }
        }
        fault(self.line(), text + ".")
    }

    fn take(&mut self, kind: &str) -> bool {
        let is = self.kind() == kind;
        self.at += usize::from(is);
        is
    }

    /// The next word must be `kind`; `opened` is what it closes.
    fn need(&mut self, kind: &str, opened: Option<&Opened>) -> Result<String> {
        if self.kind() == kind {
            self.at += 1;
            return Ok(self.tokens[self.at - 1].value.clone());
        }
        let mut wanted = if kind == "name" { "a name".to_string() } else { format!("\"{kind}\"") };
        if let Some((word, line)) = opened {
            if *line != self.line() {
                wanted += &format!(" for the \"{word}\" in line {line}");
            }
        }
        self.fail(format!("{wanted} is expected here, not {}", self.found()))
    }

    // -- names

    /// Whether the name is local. A local name of an outer function is counted for the functions between.
    fn is_local(&mut self, name: &str) -> Result<bool> {
        let Some((level, number)) = self.scopes.iter().rev().find_map(|(level, scope)| scope.get(name).map(|n| (*level, *n))) else {
            return Ok(false);
        };
        let mut many = false;
        for outer in &mut self.outer[level + 1..] {
            outer.insert(number);
            many |= outer.len() > MAX_OUTER;
        }
        if many {
            return self.fail(format!("this function uses more than {MAX_OUTER} local names from outside it"));
        }
        Ok(true)
    }

    fn add_locals(&mut self, names: &[String], hidden: usize) -> Result<()> {
        for name in names {
            self.count += 1;
            let number = self.count;
            self.scopes.last_mut().unwrap().1.insert(name.clone(), number);
        }
        *self.locals.last_mut().unwrap() += names.len() + hidden;
        if *self.locals.last().unwrap() > MAX_LOCALS {
            return self.fail(format!("more than {MAX_LOCALS} local names in one function"));
        }
        Ok(())
    }

    /// A name is read. When it is called or looked into and has no value, that is an error on the radio.
    fn uses(&mut self, name: &str, line: usize, looked_into: bool) -> Result<()> {
        if self.is_local(name)? {
        } else if self.module_line.is_none() {
            self.before.push((name.to_string(), line));
        } else if looked_into {
            self.read.push((name.to_string(), line, self.dots.len() > 1));
        }
        Ok(())
    }

    // -- statements

    fn block(&mut self) -> Result<()> {
        self.deeper()?;
        self.statements()?;
        self.depth -= 1;
        Ok(())
    }

    fn deeper(&mut self) -> Result<()> {
        self.depth += 1;
        if self.depth > MAX_LEVELS {
            return self.fail("too many blocks, brackets or operators inside each other".to_string());
        }
        Ok(())
    }

    fn statements(&mut self) -> Result<()> {
        while !self.is(&ENDS) {
            if self.take("return") {
                if !self.is(&ENDS) && self.kind() != ";" {
                    self.expressions()?;
                }
                self.take(";");
                return self.last("return");
            }
            if self.kind() == "break" {
                if *self.loops.last().unwrap() == 0 {
                    return self.fail("\"break\" stands outside a loop".to_string());
                }
                self.at += 1;
                self.take(";");
                return self.last("break");
            }
            self.statement()?;
            self.take(";");
        }
        Ok(())
    }

    fn last(&mut self, word: &str) -> Result<()> {
        if self.is(&ENDS) {
            return Ok(());
        }
        self.fail(format!("{} after \"{word}\" is not allowed: \"{word}\" must be the last statement of its block", self.found()))
    }

    /// A block with its own local names; `hidden` are the ones that Lua adds.
    fn inner(&mut self, names: &[String], in_loop: bool, hidden: usize) -> Result<()> {
        let there = *self.locals.last().unwrap();
        self.scopes.push((self.dots.len() - 1, HashMap::new()));
        self.add_locals(names, hidden)?;
        *self.loops.last_mut().unwrap() += usize::from(in_loop);
        self.block()?;
        *self.loops.last_mut().unwrap() -= usize::from(in_loop);
        self.scopes.pop();
        *self.locals.last_mut().unwrap() = there;
        Ok(())
    }

    fn statement(&mut self) -> Result<()> {
        let kind = self.kind().to_string();
        let opened: Opened = (self.tokens[self.at].value.clone(), self.line());
        match kind.as_str() {
            "if" => {
                self.at += 1;
                self.expression(0)?;
                self.need("then", None)?;
                self.inner(&[], false, 0)?;
                while self.take("elseif") {
                    self.expression(0)?;
                    self.need("then", None)?;
                    self.inner(&[], false, 0)?;
                }
                if self.take("else") {
                    self.inner(&[], false, 0)?;
                }
                self.need("end", Some(&opened))?;
            }
            "while" => {
                self.at += 1;
                self.expression(0)?;
                self.need("do", None)?;
                self.inner(&[], true, 0)?;
                self.need("end", Some(&opened))?;
            }
            "do" => {
                self.at += 1;
                self.inner(&[], false, 0)?;
                self.need("end", Some(&opened))?;
            }
            "for" => {
                self.at += 1;
                let mut names = vec![self.need("name", None)?];
                if self.take("=") {
                    self.expression(0)?;
                    self.need(",", None)?;
                    self.expression(0)?;
                    if self.take(",") {
                        self.expression(0)?;
                    }
                } else {
                    while self.take(",") {
                        names.push(self.need("name", None)?);
                    }
                    self.need("in", None)?;
                    self.expressions()?;
                }
                self.need("do", None)?;
                self.inner(&names, true, 3)?;
                self.need("end", Some(&opened))?;
            }
            "repeat" => {
                self.at += 1;
                let there = *self.locals.last().unwrap();
                self.scopes.push((self.dots.len() - 1, HashMap::new()));
                *self.loops.last_mut().unwrap() += 1;
                self.block()?;
                *self.loops.last_mut().unwrap() -= 1;
                self.need("until", Some(&opened))?;
                self.expression(0)?; // sees the names of the block
                self.scopes.pop();
                *self.locals.last_mut().unwrap() = there;
            }
            "function" => {
                self.at += 1;
                let (line, name) = (self.line(), self.need("name", None)?);
                let (mut method, mut whole) = (false, true);
                while !method && self.is(&[".", ":"]) {
                    method = self.kind() == ":";
                    whole = false;
                    self.at += 1;
                    self.need("name", None)?;
                }
                if !whole {
                    self.uses(&name, line, true)?;
                } else if !self.is_local(&name)? {
                    self.written.insert(name.clone());
                }
                let start = self.at;
                self.body(method, &opened)?;
                if whole && self.dots.len() == 1 {
                    let words: Vec<String> = self.tokens[start..self.at - 1].iter().map(|t| t.value.clone()).collect();
                    let body = words.iter().position(|w| w == ")").map_or(0, |i| i + 1);
                    self.functions.insert(name, (line, words[body..].to_vec()));
                }
            }
            "local" => {
                self.at += 1;
                if self.take("function") {
                    let name = self.need("name", None)?;
                    self.add_locals(&[name], 0)?;
                    self.body(false, &("function".to_string(), opened.1))?;
                } else {
                    let mut names = vec![self.need("name", None)?];
                    while self.take(",") {
                        names.push(self.need("name", None)?);
                    }
                    if self.take("=") {
                        self.expressions()?;
                    }
                    self.add_locals(&names, 0)?;
                }
            }
            _ => self.call_or_set()?,
        }
        Ok(())
    }

    fn call_or_set(&mut self) -> Result<()> {
        let start = self.at;
        let what = self.suffixed(true)?;
        if self.is(&["=", ","]) {
            let mut targets = vec![what];
            while self.take(",") {
                let next = self.suffixed(true)?;
                targets.push(next);
            }
            for what in targets {
                match what {
                    What::Call | What::Group => return self.fail("a value cannot be given to this".to_string()),
                    What::Name(name) => {
                        if !self.is_local(&name)? {
                            self.written.insert(name);
                        }
                    }
                    What::Field => {}
                }
            }
            self.need("=", None)?;
            return self.expressions();
        }
        if what != What::Call {
            return self.fail(format!("{} is not expected here", self.found()));
        }
        let words: Vec<&str> = self.tokens[start..self.at].iter().map(|t| t.value.as_str()).collect();
        let next = &self.tokens[start + 1].kind;
        if words[0] == "module" && self.module_line.is_none() && (next == "(" || next == "string") {
            let seeall = words.contains(&"seeall");
            self.module_line = Some(self.tokens[start].line);
            self.other_names |= seeall;
        } else if words.len() > 6 && words[1..6] == [".", "class", "(", "_M", ","] {
            let own = words[6] == "Applet" || words[6] == "AppletMeta";
            self.has_class = true;
            self.other_names |= !own;
        }
        Ok(())
    }

    fn body(&mut self, method: bool, opened: &Opened) -> Result<()> {
        let paren = ("(".to_string(), self.line());
        self.need("(", None)?;
        let mut names = if method { vec!["self".to_string()] } else { Vec::new() };
        let mut open_end = false;
        if self.kind() != ")" {
            loop {
                if self.take("...") {
                    open_end = true;
                    break;
                }
                names.push(self.need("name", None)?);
                if !self.take(",") {
                    break;
                }
            }
        }
        self.need(")", Some(&paren))?;
        self.dots.push(open_end);
        self.loops.push(0);
        self.locals.push(0);
        self.outer.push(HashSet::new());
        if open_end {
            names.push("arg".to_string());
        }
        self.inner(&names, false, 0)?;
        self.outer.pop();
        self.locals.pop();
        self.loops.pop();
        self.dots.pop();
        self.need("end", Some(opened))?;
        Ok(())
    }

    // -- expressions

    fn expressions(&mut self) -> Result<()> {
        self.expression(0)?;
        while self.take(",") {
            self.expression(0)?;
        }
        Ok(())
    }

    fn expression(&mut self, limit: usize) -> Result<()> {
        self.deeper()?;
        if self.is(&["not", "-", "#"]) {
            self.at += 1;
            self.expression(8)?;
        } else {
            self.simple()?;
        }
        while let Some((_, right)) = power(self.kind()).filter(|(left, _)| *left > limit) {
            self.at += 1;
            self.expression(right)?;
        }
        self.depth -= 1;
        Ok(())
    }

    fn simple(&mut self) -> Result<()> {
        match self.kind() {
            "number" | "nil" | "true" | "false" | "string" => self.at += 1,
            "..." => {
                if !self.dots.last().unwrap() {
                    return self.fail("\"...\" is only allowed in a function that has ... in its brackets".to_string());
                }
                self.at += 1;
            }
            "{" => self.table()?,
            "function" => {
                let opened = ("function".to_string(), self.line());
                self.at += 1;
                self.body(false, &opened)?;
            }
            _ => {
                self.suffixed(false)?;
            }
        }
        Ok(())
    }

    fn table(&mut self) -> Result<()> {
        let opened = ("{".to_string(), self.line());
        self.need("{", None)?;
        while self.kind() != "}" {
            if self.kind() == "name" && self.tokens[self.at + 1].kind == "=" {
                self.at += 2;
                self.expression(0)?;
            } else if self.kind() == "[" {
                let inner = ("[".to_string(), self.line());
                self.at += 1;
                self.expression(0)?;
                self.need("]", Some(&inner))?;
                self.need("=", None)?;
                self.expression(0)?;
            } else {
                self.expression(0)?;
            }
            if !self.take(",") && !self.take(";") {
                break;
            }
        }
        self.need("}", Some(&opened))?;
        Ok(())
    }

    /// A name or a value in brackets with what follows it. `target`: it begins a statement, so that a "=" or "," after
    /// a name sets the name.
    fn suffixed(&mut self, target: bool) -> Result<What> {
        let mut what;
        if self.kind() == "name" {
            let (name, line) = (self.tokens[self.at].value.clone(), self.line());
            self.at += 1;
            if !target || !self.is(&["=", ","]) {
                let looked_into = self.is(&[".", "[", ":", "(", "{", "string"]);
                self.uses(&name, line, looked_into)?;
            } else {
                self.is_local(&name)?;
            }
            what = What::Name(name);
        } else if self.kind() == "(" {
            let opened = ("(".to_string(), self.line());
            self.at += 1;
            self.expression(0)?;
            self.need(")", Some(&opened))?;
            what = What::Group;
        } else {
            return self.fail(format!("{} is not expected here", self.found()));
        }
        loop {
            match self.kind() {
                "." => {
                    self.at += 1;
                    self.need("name", None)?;
                    what = What::Field;
                }
                "[" => {
                    let opened = ("[".to_string(), self.line());
                    self.at += 1;
                    self.expression(0)?;
                    self.need("]", Some(&opened))?;
                    what = What::Field;
                }
                ":" => {
                    self.at += 1;
                    self.need("name", None)?;
                    if !self.is(&["(", "{", "string"]) {
                        return self.fail(format!("\"(\" is expected here, not {}", self.found()));
                    }
                    self.arguments()?;
                    what = What::Call;
                }
                "(" | "{" | "string" => {
                    self.arguments()?;
                    what = What::Call;
                }
                _ => return Ok(what),
            }
        }
    }

    fn arguments(&mut self) -> Result<()> {
        if self.take("string") {
        } else if self.kind() == "{" {
            self.table()?;
        } else {
            if self.line() != self.tokens[self.at - 1].line {
                return self.fail("a \"(\" at the beginning of a line is not clear. Put it at the end of the line before".to_string());
            }
            let opened = ("(".to_string(), self.line());
            self.at += 1;
            if self.kind() != ")" {
                self.expressions()?;
            }
            self.need(")", Some(&opened))?;
        }
        Ok(())
    }
}
