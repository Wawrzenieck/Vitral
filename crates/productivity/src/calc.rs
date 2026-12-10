//! Contas simples digitadas na busca: `2+2`, `15% de 80` não; `80*0,15`, `(3+4)^2`, `10/4`.

/// Resultado, se o texto for uma conta (precisa ter pelo menos um operador).
pub fn eval(s: &str) -> Option<f64> {
    let t: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).map(|c| match c {
        ',' => '.',
        'x' | 'X' | '×' => '*',
        '÷' => '/',
        c => c,
    }).collect();
    if t.is_empty() || !t.iter().all(|c| c.is_ascii_digit() || "+-*/^%().".contains(*c)) {
        return None;
    }
    if !t.iter().skip(1).any(|c| "+-*/^%".contains(*c)) {
        return None;
    }
    let mut p = P { t: &t, i: 0 };
    let v = p.expr()?;
    (p.i == t.len() && v.is_finite()).then_some(v)
}

/// "1.234,5" no jeito brasileiro (até 10 casas, sem zeros sobrando).
pub fn format(v: f64) -> String {
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let (sign, digits) = int.strip_prefix('-').map_or(("", int), |d| ("-", d));
    let mut g = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            g.push('.');
        }
        g.push(c);
    }
    if frac.is_empty() { format!("{sign}{g}") } else { format!("{sign}{g},{frac}") }
}

struct P<'a> {
    t: &'a [char],
    i: usize,
}

impl P<'_> {
    fn peek(&self) -> Option<char> {
        self.t.get(self.i).copied()
    }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(c @ ('+' | '-')) = self.peek() {
            self.i += 1;
            let r = self.term()?;
            v = if c == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        loop {
            match self.peek() {
                Some(c @ ('*' | '/')) => {
                    self.i += 1;
                    let r = self.power()?;
                    v = if c == '*' { v * r } else { v / r };
                }
                Some('%') => {
                    self.i += 1;
                    v /= 100.0;
                }
                _ => return Some(v),
            }
        }
    }
    fn power(&mut self) -> Option<f64> {
        let b = self.unary()?;
        if self.peek() == Some('^') {
            self.i += 1;
            let e = self.power()?;
            return Some(b.powf(e));
        }
        Some(b)
    }
    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' => {
                self.i += 1;
                Some(-self.unary()?)
            }
            '+' => {
                self.i += 1;
                self.unary()
            }
            '(' => {
                self.i += 1;
                let v = self.expr()?;
                (self.peek() == Some(')')).then(|| self.i += 1)?;
                Some(v)
            }
            _ => {
                let start = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.i += 1;
                }
                self.t[start..self.i].iter().collect::<String>().parse().ok()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contas() {
        assert_eq!(eval("2+2"), Some(4.0));
        assert_eq!(eval("(3+4)^2"), Some(49.0));
        assert_eq!(eval("80*0,15"), Some(12.0));
        assert_eq!(eval("-3*-2"), Some(6.0));
        assert_eq!(eval("50%"), Some(0.5));
        assert_eq!(eval("42"), None);
        assert_eq!(eval("chrome"), None);
        assert_eq!(eval("1/0"), None);
        assert_eq!(format(1234567.5), "1.234.567,5");
        assert_eq!(format(-0.25), "-0,25");
        assert_eq!(format(1.0 / 3.0), "0,3333333333");
    }
}
