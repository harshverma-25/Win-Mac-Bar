//! Zero-`eval` bounded recursive-descent safe math evaluator matching WinBar v2.

const MAX_EXPR_LEN: usize = 80;
const MAX_DEPTH: usize = 16;
const MAX_NODES: usize = 64;

/// Evaluates an arithmetic/percentage expression safely without dynamic code execution.
pub fn eval_math(expr: &str) -> Option<(String, String)> {
    let s = expr.trim();
    if s.is_empty() || s.len() > MAX_EXPR_LEN {
        return None;
    }
    let clean = strip_thousand_commas(s).replace('×', "*").replace('÷', "/");

    if let Some(res) = eval_percent_pattern(&clean) {
        return Some(res);
    }

    let low = clean.to_ascii_lowercase();
    let has_fn = [
        "sqrt(", "sin(", "cos(", "tan(", "log(", "log10(", "abs(", "round(",
    ]
    .iter()
    .any(|fn_name| low.contains(fn_name));
    if !has_fn
        && (!clean.chars().any(|c| c.is_ascii_digit())
            || !clean
                .chars()
                .any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | '^' | '(' | ')')))
    {
        return None;
    }

    let mut parser = Parser::new(&clean);
    let val = parser.parse_expr(0).ok()?;
    parser.skip_ws();
    if !parser.is_eof() || !val.is_finite() || val.abs() > 1e100 {
        return None;
    }
    Some((format_num(val), s.to_owned()))
}

fn strip_thousand_commas(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    for (i, ch) in s.char_indices() {
        if ch == ','
            && i > 0
            && i + 3 < bytes.len()
            && bytes[i - 1].is_ascii_digit()
            && bytes[i + 1..i + 4].iter().all(u8::is_ascii_digit)
        {
            continue;
        }
        out.push(ch);
    }
    out
}

fn eval_percent_pattern(clean: &str) -> Option<(String, String)> {
    let lower = clean.to_ascii_lowercase();
    if let Some((left, right)) = lower.split_once("% of ") {
        let pct: f64 = left.trim().parse().ok()?;
        let base: f64 = right.trim().parse().ok()?;
        let val = (pct / 100.0) * base;
        if val.is_finite() {
            return Some((format_num(val), format!("{pct}% of {base}")));
        }
    }
    if let Some(trimmed) = clean.trim().strip_suffix('%') {
        for op in ['+', '-'] {
            if let Some((left, right)) = trimmed.rsplit_once(op)
                && let (Ok(base), Ok(pct)) =
                    (left.trim().parse::<f64>(), right.trim().parse::<f64>())
            {
                let delta = base * (pct / 100.0);
                let val = if op == '+' {
                    base + delta
                } else {
                    base - delta
                };
                if val.is_finite() {
                    return Some((format_num(val), format!("{base} {op} {pct}%")));
                }
            }
        }
    }
    None
}

/// Formats finite numbers cleanly with thousand separators matching WinBar v2 (`_fmt_num`).
pub fn format_num(val: f64) -> String {
    if !val.is_finite() {
        return val.to_string();
    }
    if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
        return add_commas(format!("{}", val.round() as i64));
    }
    let formatted = format!("{val:.6}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if let Some((int_p, frac_p)) = trimmed.split_once('.') {
        format!("{}.{frac_p}", add_commas(int_p.to_owned()))
    } else {
        add_commas(trimmed.to_owned())
    }
}

fn add_commas(digits: String) -> String {
    let (neg, body) = match digits.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", digits.as_str()),
    };
    let len = body.len();
    let mut out = String::with_capacity(digits.len() + len / 3);
    out.push_str(neg);
    for (i, ch) in body.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
    nodes: usize,
}

impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            src: s.as_bytes(),
            pos: 0,
            nodes: 0,
        }
    }

    fn bump_node(&mut self) -> Result<(), ()> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            Err(())
        } else {
            Ok(())
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn parse_expr(&mut self, depth: usize) -> Result<f64, ()> {
        if depth > MAX_DEPTH {
            return Err(());
        }
        let mut lhs = self.parse_term(depth + 1)?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    lhs += self.parse_term(depth + 1)?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    lhs -= self.parse_term(depth + 1)?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self, depth: usize) -> Result<f64, ()> {
        let mut lhs = self.parse_power(depth + 1)?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    lhs *= self.parse_power(depth + 1)?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let rhs = self.parse_power(depth + 1)?;
                    if rhs == 0.0 {
                        return Err(());
                    }
                    lhs /= rhs;
                }
                Some(b'%') => {
                    self.pos += 1;
                    let rhs = self.parse_power(depth + 1)?;
                    if rhs == 0.0 {
                        return Err(());
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_power(&mut self, depth: usize) -> Result<f64, ()> {
        let base = self.parse_unary(depth + 1)?;
        self.skip_ws();
        if self.peek() == Some(b'^') {
            self.pos += 1;
            let exp = self.parse_power(depth + 1)?;
            if exp.abs() > 100.0 {
                return Err(());
            }
            if base != 0.0 && base.abs().log10() * exp > 100.0 {
                return Err(());
            }
            let out = base.powf(exp);
            return if out.is_finite() { Ok(out) } else { Err(()) };
        }
        Ok(base)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<f64, ()> {
        if depth > MAX_DEPTH {
            return Err(());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.parse_unary(depth + 1)?)
            }
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary(depth + 1)
            }
            _ => self.parse_primary(depth + 1),
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Result<f64, ()> {
        self.bump_node()?;
        self.skip_ws();
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let v = self.parse_expr(depth + 1)?;
                self.skip_ws();
                if self.peek() != Some(b')') {
                    return Err(());
                }
                self.pos += 1;
                Ok(v)
            }
            Some(b'0'..=b'9' | b'.') => self.parse_number(),
            Some(b'a'..=b'z' | b'A'..=b'Z') => self.parse_ident_or_call(depth + 1),
            _ => Err(()),
        }
    }

    fn parse_number(&mut self) -> Result<f64, ()> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == b'.' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let s = std::str::from_utf8(&self.src[start..self.pos]).map_err(|_| ())?;
        s.parse::<f64>().map_err(|_| ())
    }

    fn parse_ident_or_call(&mut self, depth: usize) -> Result<f64, ()> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() {
                self.pos += 1;
            } else {
                break;
            }
        }
        let name = std::str::from_utf8(&self.src[start..self.pos])
            .map_err(|_| ())?
            .to_ascii_lowercase();
        self.skip_ws();
        if self.peek() != Some(b'(') {
            return match name.as_str() {
                "pi" => Ok(std::f64::consts::PI),
                "e" => Ok(std::f64::consts::E),
                _ => Err(()),
            };
        }
        self.pos += 1;
        let arg = self.parse_expr(depth + 1)?;
        self.skip_ws();
        if self.peek() != Some(b')') {
            return Err(());
        }
        self.pos += 1;
        let val = match name.as_str() {
            "sqrt" => arg.sqrt(),
            "sin" => arg.to_radians().sin(),
            "cos" => arg.to_radians().cos(),
            "tan" => arg.to_radians().tan(),
            "log" => arg.ln(),
            "log10" => arg.log10(),
            "abs" => arg.abs(),
            "round" => arg.round(),
            _ => return Err(()),
        };
        if val.is_finite() { Ok(val) } else { Err(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_arithmetic_percentages_and_functions_safely() {
        assert_eq!(eval_math("1,200 * 12").unwrap().0, "14,400");
        assert_eq!(eval_math("15% of 240").unwrap().0, "36");
        assert_eq!(eval_math("500 + 18%").unwrap().0, "590");
        assert_eq!(eval_math("sqrt(81) + 2^3").unwrap().0, "17");
        assert_eq!(eval_math("sin(30)").unwrap().0, "0.5");
        assert!(eval_math("2^9999").is_none());
        assert!(eval_math("1 / 0").is_none());
        assert!(eval_math("notepad").is_none());
    }
}
