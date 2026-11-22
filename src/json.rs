//! Minimal JSON reader/writer (std only).  Objects keep insertion order so a saved
//! config.json stays readable and diff-friendly.

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Value>),
    Obj(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Obj(v) => v.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Value::Str(s) = self { Some(s) } else { None }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        if let Value::Bool(b) = self { Some(*b) } else { None }
    }
    pub fn as_arr(&self) -> Option<&Vec<Value>> {
        if let Value::Arr(a) = self { Some(a) } else { None }
    }
    pub fn is_obj(&self) -> bool { matches!(self, Value::Obj(_)) }

    pub fn str(s: impl Into<String>) -> Value { Value::Str(s.into()) }
    pub fn num(n: impl Into<f64>) -> Value { Value::Num(n.into()) }
    pub fn obj(items: Vec<(&str, Value)>) -> Value {
        Value::Obj(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    pub fn to_pretty(&self) -> String {
        let mut out = String::new();
        write_value(self, 0, &mut out);
        out.push('\n');
        out
    }
}

fn write_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_num(n: f64, out: &mut String) {
    if !n.is_finite() {
        out.push_str("null");
    } else if n.fract() == 0.0 && n.abs() < 1e15 {
        out.push_str(&format!("{}", n as i64));
    } else {
        out.push_str(&format!("{}", n));
    }
}

fn write_value(v: &Value, ind: usize, out: &mut String) {
    let pad = |n: usize| "  ".repeat(n);
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Num(n) => write_num(*n, out),
        Value::Str(s) => write_str(s, out),
        Value::Arr(a) if a.is_empty() => out.push_str("[]"),
        Value::Arr(a) => {
            out.push_str("[\n");
            for (i, x) in a.iter().enumerate() {
                out.push_str(&pad(ind + 1));
                write_value(x, ind + 1, out);
                if i + 1 < a.len() { out.push(','); }
                out.push('\n');
            }
            out.push_str(&pad(ind));
            out.push(']');
        }
        Value::Obj(o) if o.is_empty() => out.push_str("{}"),
        Value::Obj(o) => {
            out.push_str("{\n");
            for (i, (k, x)) in o.iter().enumerate() {
                out.push_str(&pad(ind + 1));
                write_str(k, out);
                out.push_str(": ");
                write_value(x, ind + 1, out);
                if i + 1 < o.len() { out.push(','); }
                out.push('\n');
            }
            out.push_str(&pad(ind));
            out.push('}');
        }
    }
}

pub fn parse(text: &str) -> Result<Value, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text); // tolerate a UTF-8 BOM (Notepad adds one)
    let mut p = Parser { s: text.as_bytes(), i: 0, depth: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.s.len() {
        return Err(format!("unexpected trailing data at byte {}", p.i));
    }
    Ok(v)
}

struct Parser<'a> { s: &'a [u8], i: usize, depth: usize }

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') { self.i += 1; }
    }
    fn peek(&self) -> Option<u8> { self.s.get(self.i).copied() }
    fn err<T>(&self, m: &str) -> Result<T, String> { Err(format!("{} at byte {}", m, self.i)) }

    fn value(&mut self) -> Result<Value, String> {
        match self.peek() {
            None => self.err("unexpected end"),
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Value::Str(self.string()?)),
            Some(b't') => self.lit("true", Value::Bool(true)),
            Some(b'f') => self.lit("false", Value::Bool(false)),
            Some(b'n') => self.lit("null", Value::Null),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            Some(_) => self.err("unexpected character"),
        }
    }
    fn lit(&mut self, word: &str, v: Value) -> Result<Value, String> {
        if self.s[self.i..].starts_with(word.as_bytes()) { self.i += word.len(); Ok(v) } else { self.err("bad literal") }
    }
    fn number(&mut self) -> Result<Value, String> {
        let st = self.i;
        while self.i < self.s.len() && matches!(self.s[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') { self.i += 1; }
        std::str::from_utf8(&self.s[st..self.i]).ok().and_then(|t| t.parse::<f64>().ok())
            .map(Value::Num).ok_or_else(|| format!("bad number at byte {}", st))
    }
    fn hex4(&mut self) -> Result<u32, String> {
        if self.i + 4 > self.s.len() { return self.err("bad \\u escape"); }
        let t = std::str::from_utf8(&self.s[self.i..self.i + 4]).map_err(|_| "bad \\u escape".to_string())?;
        let n = u32::from_str_radix(t, 16).map_err(|_| format!("bad \\u escape at byte {}", self.i))?;
        self.i += 4;
        Ok(n)
    }
    fn string(&mut self) -> Result<String, String> {
        self.i += 1; // opening quote
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = match self.peek() { Some(c) => c, None => return self.err("unterminated string") };
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = match self.peek() { Some(e) => e, None => return self.err("bad escape") };
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"', b'\\' => '\\', b'/' => '/', b'b' => '\u{8}', b'f' => '\u{c}',
                        b'n' => '\n', b'r' => '\r', b't' => '\t',
                        b'u' => {
                            let mut cp = self.hex4()?;
                            if (0xD800..0xDC00).contains(&cp) && self.s[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                let lo = self.hex4()?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                } else { cp = 0xFFFD; }
                            }
                            char::from_u32(cp).unwrap_or('\u{FFFD}')
                        }
                        _ => return self.err("bad escape"),
                    };
                    let mut b = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
                }
                c => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|_| "invalid UTF-8 in string".to_string())
    }
    fn array(&mut self) -> Result<Value, String> {
        self.depth += 1;
        if self.depth > 64 { return self.err("nesting too deep"); }
        self.i += 1;
        let mut v = Vec::new();
        self.ws();
        if self.peek() == Some(b']') { self.i += 1; self.depth -= 1; return Ok(Value::Arr(v)); }
        loop {
            self.ws();
            v.push(self.value()?);
            self.ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b']') => { self.i += 1; break; }
                _ => return self.err("expected , or ]"),
            }
        }
        self.depth -= 1;
        Ok(Value::Arr(v))
    }
    fn object(&mut self) -> Result<Value, String> {
        self.depth += 1;
        if self.depth > 64 { return self.err("nesting too deep"); }
        self.i += 1;
        let mut v: Vec<(String, Value)> = Vec::new();
        self.ws();
        if self.peek() == Some(b'}') { self.i += 1; self.depth -= 1; return Ok(Value::Obj(v)); }
        loop {
            self.ws();
            if self.peek() != Some(b'"') { return self.err("expected string key"); }
            let k = self.string()?;
            self.ws();
            if self.peek() != Some(b':') { return self.err("expected :"); }
            self.i += 1;
            self.ws();
            let val = self.value()?;
            if let Some(slot) = v.iter_mut().find(|(kk, _)| *kk == k) { slot.1 = val; } else { v.push((k, val)); }
            self.ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b'}') => { self.i += 1; break; }
                _ => return self.err("expected , or }"),
            }
        }
        self.depth -= 1;
        Ok(Value::Obj(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let src = r#"{"a":1,"b":[true,null,"x\né😀"],"c":{"d":2.5},"e":"\\\\srv\\share"}"#;
        let v = parse(src).unwrap();
        assert_eq!(v.get("a").unwrap().as_f64(), Some(1.0));
        assert_eq!(v.get("e").unwrap().as_str(), Some("\\\\srv\\share"));
        assert_eq!(v.get("b").unwrap().as_arr().unwrap()[2].as_str(), Some("x\né😀"));
        let again = parse(&v.to_pretty()).unwrap();
        assert_eq!(v, again);
    }
    #[test]
    fn rejects_garbage() {
        assert!(parse("{").is_err());
        assert!(parse("{\"a\":1} x").is_err());
        assert!(parse("[1,]").is_err());
        assert!(parse(&"[".repeat(100)).is_err());
    }
    #[test]
    fn bom_and_ints() {
        let v = parse("\u{feff}{\"n\": 3}").unwrap();
        assert_eq!(v.to_pretty(), "{\n  \"n\": 3\n}\n");
    }
}
