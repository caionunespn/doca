//! A one-line calculator.

const BACKGROUND: usize = 40;

/// What separates thousands and decimals.
pub type Signs = (char, char);

/// The result already formatted, or `None` if the text isn't clearly a calculation.
pub fn calculate(text: &str) -> Option<String> {
    calculate_with(text, signs())
}

/// Those of the current language.
pub fn signs() -> Signs {
    match doca_i18n::tag() {
        _ if !doca_i18n::comma() => (',', '.'),
        "fr-FR" => ('\u{202f}', ','),
        _ => ('.', ','),
    }
}

fn calculate_with(text: &str, signs: Signs) -> Option<String> {
    let s = text.trim();
    let s = s.strip_suffix('=').unwrap_or(s).trim_end();
    if date(s) {
        return None;
    }
    let mut c = Calc { s, background: 0, sums: 0, comma: signs.1 == ',', space: signs.0 == '\u{202f}' };
    let r = c.addition()?;
    (c.s.trim_start().is_empty() && c.sums > 0).then(|| write_out(r.0, signs))
}

/// "2026-12-25" and "25/12/2026" are dates; "10/5/2" is a calculation.
fn date(s: &str) -> bool {
    ['-', '/'].iter().any(|&sep| {
        let p: Vec<&str> = s.split(sep).collect();
        let n = |s: &str, max: u32| s.len() <= 2 && s.parse().is_ok_and(|v: u32| (1..=max).contains(&v)) && s.bytes().all(|b| b.is_ascii_digit());
        let year = |s: &str, dimension: &[usize]| dimension.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
        matches!(p[..], [a, b, c] if (year(a, &[4]) && n(b, 12) && n(c, 31)) || (year(c, &[2, 4]) && ((n(a, 31) && n(b, 12)) || (n(a, 12) && n(b, 31)))))
    })
}

struct Calc<'a> {
    s: &'a str,
    background: usize,
    /// How many operations between two numbers; with none, it isn't a calculation.
    sums: usize,
    /// Whether decimals take a comma.
    comma: bool,
    /// Whether thousands take a space.
    space: bool,
}

/// The value, and whether it is a bare percentage: in "200 + 10%" it is of the 200.
type Value = (f64, bool);

impl Calc<'_> {
    fn come(&mut self, options: &[(char, char)]) -> Option<char> {
        let s = self.s.trim_start();
        let c = s.chars().next()?;
        let (_, op) = options.iter().find(|(de, _)| *de == c)?;
        self.s = &s[c.len_utf8()..];
        Some(*op)
    }
    fn addition(&mut self) -> Option<Value> {
        self.background += 1;
        if self.background > BACKGROUND {
            return None;
        }
        let mut a = self.product()?;
        while let Some(op) = self.come(&[('+', '+'), ('-', '-'), ('−', '-')]) {
            let b = self.product()?;
            let b = if b.1 && !a.1 { a.0 * b.0 } else { b.0 };
            let r = if op == '+' { a.0 + b } else { a.0 - b };
            // 0.1 + 0.2 - 0.3 would leave a tiny remainder, which is neither zero nor a divisor.
            a = (if r.abs() < a.0.abs().max(b.abs()) * 1e-15 { 0.0 } else { r }, false);
            self.sums += 1;
        }
        self.background -= 1;
        a.0.is_finite().then_some(a)
    }
    fn product(&mut self) -> Option<Value> {
        let mut a = self.signal()?;
        loop {
            let rest = self.s.trim_start();
            let word = |p: &str| Some(&rest[rest.get(..p.len()).filter(|d| d.eq_ignore_ascii_case(p))?.len()..]).filter(|r| r.starts_with([' ', '(']));
            let de = ["de", "of", "von"].into_iter().filter(|_| a.1).find_map(word);
            let op = if let Some(after) = de {
                self.s = after;
                '*'
            } else {
                match self.come(&[('*', '*'), ('×', '*'), ('/', '/'), ('÷', '/')]) {
                    Some(op) => op,
                    None => return Some(a),
                }
            };
            let b = self.signal()?.0;
            if op == '/' && b == 0.0 {
                return None;
            }
            a = (if op == '*' { a.0 * b } else { a.0 / b }, false);
            self.sums += 1;
        }
    }
    fn signal(&mut self) -> Option<Value> {
        self.background += 1;
        if self.background > BACKGROUND {
            return None;
        }
        let r = match self.come(&[('-', '-'), ('−', '-'), ('+', '+')]) {
            Some(op) => self.signal().map(|(v, p)| (if op == '-' { -v } else { v }, p)),
            None => self.power_of(),
        };
        self.background -= 1;
        r
    }
    fn power_of(&mut self) -> Option<Value> {
        let a = self.number()?;
        if self.come(&[('^', '^')]).is_none() {
            return Some(a);
        }
        // The exponent may have a sign and another power: 2^3^2 is 2^9.
        let b = self.signal()?.0;
        self.sums += 1;
        // 0^-1 gives infinity, which is a division by zero.
        Some(a.0.powf(b)).filter(|r| r.is_finite()).map(|r| (r, false))
    }
    fn number(&mut self) -> Option<Value> {
        let mut v = if self.come(&[('(', '(')]).is_some() {
            let v = self.addition()?.0;
            self.come(&[(')', ')')])?;
            v
        } else {
            let s = self.s.trim_start();
            let integer_part = if self.space { with_spaces(s) } else { 0 };
            let end = s[integer_part..].find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').map_or(s.len(), |n| integer_part + n);
            self.s = &s[end..];
            read(&s[..end].replace(SPACES, ""), self.comma)?
        };
        let mut percent = false;
        while self.come(&[('%', '%')]).is_some() {
            v /= 100.0;
            percent = true;
        }
        Some((v, percent))
    }
}

/// The one from the French calculation, and the ones it turns into when pasted.
const SPACES: [char; 3] = ['\u{202f}', '\u{a0}', ' '];

/// How far a "1 500 000" goes, or 0 if it isn't one: "2 3" is two numbers.
fn with_spaces(s: &str) -> usize {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let mut end = digits(s);
    if !(1..=3).contains(&end) || s.starts_with('0') {
        return 0;
    }
    while let Some(c) = s[end..].chars().next().filter(|c| SPACES.contains(c)) {
        let group = end + c.len_utf8();
        if digits(&s[group..]) != 3 {
            break;
        }
        end = group + 3;
    }
    end
}

/// Decimal comma or point. When in doubt, the language's way wins: "1.500" is one thousand five hundred in Portuguese
/// and one and a half in English.
pub fn read(s: &str, comma: bool) -> Option<f64> {
    let thousands = |s: &str, sep: char| {
        let mut p = s.split(sep);
        p.next().is_some_and(|a| (1..=3).contains(&a.len()) && !a.starts_with('0')) && p.all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
    };
    if !s.starts_with(|c: char| c.is_ascii_digit()) || !s.ends_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let cleaned = match (s.rfind('.'), s.rfind(',')) {
        (Some(p), Some(v)) => {
            let (cut, sep) = if p > v { (p, ',') } else { (v, '.') };
            if !thousands(&s[..cut], sep) {
                return None;
            }
            format!("{}.{}", s[..cut].replace(sep, ""), &s[cut + 1..])
        }
        (Some(_), None) if comma && thousands(s, '.') => s.replace('.', ""),
        (None, Some(p)) if (!comma || s.find(',') != Some(p)) && thousands(s, ',') => s.replace(',', ""),
        _ => s.replace(',', "."),
    };
    // With two points still here, `parse` refuses.
    cleaned.parse().ok()
}

pub fn write_out(v: f64, (thousands_sep, decimal): Signs) -> String {
    let a = v.abs();
    if a != 0.0 && !(1e-9..1e15).contains(&a) {
        let s = format!("{v:.9e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        return format!("{}e{e}", m.trim_end_matches('0').trim_end_matches('.').replace('.', &decimal.to_string()));
    }
    // Fifteen digits is what an f64 guarantees.
    let order = if a > 0.0 { a.log10().floor() as i32 } else { 0 };
    let s = format!("{a:.*}", if order < 0 { 9 - order } else { (14 - order).clamp(0, 10) } as usize);
    let (integer_part, rest) = s.split_once('.').unwrap_or((&s, ""));
    let mut r = String::new();
    for (i, c) in integer_part.chars().enumerate() {
        if i > 0 && (integer_part.len() - i) % 3 == 0 {
            r.push(thousands_sep);
        }
        r.push(c);
    }
    let rest = rest.trim_end_matches('0');
    if !rest.is_empty() {
        r = format!("{r}{decimal}{rest}");
    }
    if v < 0.0 {
        r.insert(0, '-');
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        for (t, r) in [
            ("2+2", "4"),
            ("2 + 3 * 4 =", "14"),
            ("(2+3)*4", "20"),
            ("10/4", "2,5"),
            ("10-5-2", "3"),
            ("2^3^2", "512"),
            ("-2^2+0", "-4"),
            ("2^-1", "0,5"),
            ("2*-3", "-6"),
            ("15% de 300", "45"),
            ("10 + 15% DE 300", "55"),
            ("50%*80", "40"),
            ("200 + 10%", "220"),
            ("200 - 10%", "180"),
            ("10% + 5%", "0,15"),
            ("1,5+1.5", "3"),
            ("0.125*2", "0,25"),
            ("1.500*2", "3.000"),
            ("1.234,56*2", "2.469,12"),
            ("1,234.56*2", "2.469,12"),
            ("1000000*1,5", "1.500.000"),
            ("0,1+0,2", "0,3"),
            ("0,1+0,2-0,3", "0"),
            ("1/3", "0,3333333333"),
            ("100,1*3", "300,3"),
            ("-1234-1", "-1.235"),
            ("999999999999999*1", "999.999.999.999.999"),
            ("10^20*1,5", "1,5e20"),
            ("6 ÷ 2 × 5", "15"),
            ("24/7/2", "1,7142857143"),
        ] {
            assert_eq!(calculate(t).as_deref(), Some(r), "{t}");
        }
    }

    #[test]
    fn each_language_with_its_own_signs() {
        for (t, r) in [("1,500*2", "3,000"), ("1.500*2", "3"), ("1,234.56*2", "2,469.12"), ("1,5*2", "3"), ("10/4", "2.5"), ("15% of 300", "45"), ("15% von 300", "45")] {
            assert_eq!(calculate_with(t, (',', '.')).as_deref(), Some(r), "{t}");
        }
        let french = |t| calculate_with(t, ('\u{202f}', ','));
        // The result gets read back, also with the regular space left after pasting.
        for (t, r) in [("1000*1,5", "1\u{202f}500"), ("1\u{202f}500+1", "1\u{202f}501"), ("1 000 500,5 + 1", "1\u{202f}000\u{202f}501,5"), ("2 * 3", "6")] {
            assert_eq!(french(t).as_deref(), Some(r), "{t}");
        }
        assert!(["2 3", "1 50+1", "1000 500+1", "2 3+1"].iter().all(|t| french(t).is_none()));
    }

    #[test]
    fn what_is_not_a_sum() {
        let many = [format!("{}1+1{}", "(".repeat(5000), ")".repeat(5000)), format!("1+{}1", "-".repeat(5000)), format!("1{}", "^1".repeat(5000))];
        let cases = [
            "",
            "7",
            "-7",
            "(7)",
            "50%",
            "1.234,5",
            "2026-12-25",
            "25/12/2026",
            "25-12-26",
            "1/0",
            "1/(2-2)",
            "5/(0,1+0,2-0,3)",
            "0^-1",
            "(-8)^0,5",
            "9^9^9",
            "2+",
            "*2",
            "2 3",
            "2(3)",
            "10 % 3",
            "(1+2",
            "1+2)",
            "1..2+1",
            "1,2,3+1",
            "1.23.4+1",
            "3-em-1",
            "15% de",
            "15 de 300",
            "15% desconto",
            "c++",
            "a+b",
            "192.168.0.1",
            "=",
            "é+1",
        ];
        for t in cases.into_iter().chain(many.iter().map(String::as_str)) {
            assert_eq!(calculate(t), None, "{}", t.chars().take(30).collect::<String>());
        }
    }
}
