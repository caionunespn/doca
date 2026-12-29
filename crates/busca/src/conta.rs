//! Uma calculadora de uma linha.

const FUNDO: usize = 40;

/// O que separa os milhares e os decimais.
pub type Sinais = (char, char);

/// O resultado já escrito, ou `None` se o texto não é claramente uma conta.
pub fn calcular(texto: &str) -> Option<String> {
    calcular_com(texto, sinais())
}

/// Os da língua em uso.
pub fn sinais() -> Sinais {
    match doca_idioma::etiqueta() {
        _ if !doca_idioma::virgula() => (',', '.'),
        "fr-FR" => ('\u{202f}', ','),
        _ => ('.', ','),
    }
}

fn calcular_com(texto: &str, sinais: Sinais) -> Option<String> {
    let s = texto.trim();
    let s = s.strip_suffix('=').unwrap_or(s).trim_end();
    if data(s) {
        return None;
    }
    let mut c = Conta { s, fundo: 0, contas: 0, virgula: sinais.1 == ',', espaco: sinais.0 == '\u{202f}' };
    let r = c.soma()?;
    (c.s.trim_start().is_empty() && c.contas > 0).then(|| escrever(r.0, sinais))
}

/// "2026-12-25" e "25/12/2026" são datas; "10/5/2" é uma conta.
fn data(s: &str) -> bool {
    ['-', '/'].iter().any(|&sep| {
        let p: Vec<&str> = s.split(sep).collect();
        let n = |s: &str, max: u32| s.len() <= 2 && s.parse().is_ok_and(|v: u32| (1..=max).contains(&v)) && s.bytes().all(|b| b.is_ascii_digit());
        let ano = |s: &str, tam: &[usize]| tam.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
        matches!(p[..], [a, b, c] if (ano(a, &[4]) && n(b, 12) && n(c, 31)) || (ano(c, &[2, 4]) && ((n(a, 31) && n(b, 12)) || (n(a, 12) && n(b, 31)))))
    })
}

struct Conta<'a> {
    s: &'a str,
    fundo: usize,
    /// Quantas operações entre dois números; sem nenhuma, não é uma conta.
    contas: usize,
    /// Se os decimais levam vírgula.
    virgula: bool,
    /// Se os milhares levam espaço.
    espaco: bool,
}

/// O valor, e se é uma porcentagem solta: em "200 + 10%" ela é do 200.
type Valor = (f64, bool);

impl Conta<'_> {
    fn come(&mut self, opcoes: &[(char, char)]) -> Option<char> {
        let s = self.s.trim_start();
        let c = s.chars().next()?;
        let (_, op) = opcoes.iter().find(|(de, _)| *de == c)?;
        self.s = &s[c.len_utf8()..];
        Some(*op)
    }
    fn soma(&mut self) -> Option<Valor> {
        self.fundo += 1;
        if self.fundo > FUNDO {
            return None;
        }
        let mut a = self.produto()?;
        while let Some(op) = self.come(&[('+', '+'), ('-', '-'), ('−', '-')]) {
            let b = self.produto()?;
            let b = if b.1 && !a.1 { a.0 * b.0 } else { b.0 };
            let r = if op == '+' { a.0 + b } else { a.0 - b };
            // 0,1 + 0,2 - 0,3 deixaria um resto minúsculo, que não é zero nem divisor.
            a = (if r.abs() < a.0.abs().max(b.abs()) * 1e-15 { 0.0 } else { r }, false);
            self.contas += 1;
        }
        self.fundo -= 1;
        a.0.is_finite().then_some(a)
    }
    fn produto(&mut self) -> Option<Valor> {
        let mut a = self.sinal()?;
        loop {
            let resto = self.s.trim_start();
            let palavra = |p: &str| Some(&resto[resto.get(..p.len()).filter(|d| d.eq_ignore_ascii_case(p))?.len()..]).filter(|r| r.starts_with([' ', '(']));
            let de = ["de", "of", "von"].into_iter().filter(|_| a.1).find_map(palavra);
            let op = if let Some(depois) = de {
                self.s = depois;
                '*'
            } else {
                match self.come(&[('*', '*'), ('×', '*'), ('/', '/'), ('÷', '/')]) {
                    Some(op) => op,
                    None => return Some(a),
                }
            };
            let b = self.sinal()?.0;
            if op == '/' && b == 0.0 {
                return None;
            }
            a = (if op == '*' { a.0 * b } else { a.0 / b }, false);
            self.contas += 1;
        }
    }
    fn sinal(&mut self) -> Option<Valor> {
        self.fundo += 1;
        if self.fundo > FUNDO {
            return None;
        }
        let r = match self.come(&[('-', '-'), ('−', '-'), ('+', '+')]) {
            Some(op) => self.sinal().map(|(v, p)| (if op == '-' { -v } else { v }, p)),
            None => self.potencia(),
        };
        self.fundo -= 1;
        r
    }
    fn potencia(&mut self) -> Option<Valor> {
        let a = self.numero()?;
        if self.come(&[('^', '^')]).is_none() {
            return Some(a);
        }
        // O expoente pode ter sinal e outra potência: 2^3^2 é 2^9.
        let b = self.sinal()?.0;
        self.contas += 1;
        // 0^-1 dá infinito, que é uma divisão por zero.
        Some(a.0.powf(b)).filter(|r| r.is_finite()).map(|r| (r, false))
    }
    fn numero(&mut self) -> Option<Valor> {
        let mut v = if self.come(&[('(', '(')]).is_some() {
            let v = self.soma()?.0;
            self.come(&[(')', ')')])?;
            v
        } else {
            let s = self.s.trim_start();
            let inteiro = if self.espaco { com_espacos(s) } else { 0 };
            let fim = s[inteiro..].find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').map_or(s.len(), |n| inteiro + n);
            self.s = &s[fim..];
            ler(&s[..fim].replace(ESPACOS, ""), self.virgula)?
        };
        let mut porcento = false;
        while self.come(&[('%', '%')]).is_some() {
            v /= 100.0;
            porcento = true;
        }
        Some((v, porcento))
    }
}

/// O da conta francesa, e os que ele vira ao ser colado.
const ESPACOS: [char; 3] = ['\u{202f}', '\u{a0}', ' '];

/// Até onde vai um "1 500 000", ou 0 se não for um: em "2 3" são dois números.
fn com_espacos(s: &str) -> usize {
    let algarismos = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let mut fim = algarismos(s);
    if !(1..=3).contains(&fim) || s.starts_with('0') {
        return 0;
    }
    while let Some(c) = s[fim..].chars().next().filter(|c| ESPACOS.contains(c)) {
        let grupo = fim + c.len_utf8();
        if algarismos(&s[grupo..]) != 3 {
            break;
        }
        fim = grupo + 3;
    }
    fim
}

/// Vírgula ou ponto decimal. Onde há dúvida vale o jeito da língua: "1.500" é mil e quinhentos em português e um e
/// meio em inglês.
pub fn ler(s: &str, virgula: bool) -> Option<f64> {
    let milhares = |s: &str, sep: char| {
        let mut p = s.split(sep);
        p.next().is_some_and(|a| (1..=3).contains(&a.len()) && !a.starts_with('0')) && p.all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
    };
    if !s.starts_with(|c: char| c.is_ascii_digit()) || !s.ends_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let limpo = match (s.rfind('.'), s.rfind(',')) {
        (Some(p), Some(v)) => {
            let (corte, sep) = if p > v { (p, ',') } else { (v, '.') };
            if !milhares(&s[..corte], sep) {
                return None;
            }
            format!("{}.{}", s[..corte].replace(sep, ""), &s[corte + 1..])
        }
        (Some(_), None) if virgula && milhares(s, '.') => s.replace('.', ""),
        (None, Some(p)) if (!virgula || s.find(',') != Some(p)) && milhares(s, ',') => s.replace(',', ""),
        _ => s.replace(',', "."),
    };
    // Com dois pontos ainda aqui, `parse` recusa.
    limpo.parse().ok()
}

pub fn escrever(v: f64, (milhar, decimal): Sinais) -> String {
    let a = v.abs();
    if a != 0.0 && !(1e-9..1e15).contains(&a) {
        let s = format!("{v:.9e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        return format!("{}e{e}", m.trim_end_matches('0').trim_end_matches('.').replace('.', &decimal.to_string()));
    }
    // Quinze algarismos é o que um f64 garante.
    let ordem = if a > 0.0 { a.log10().floor() as i32 } else { 0 };
    let s = format!("{a:.*}", if ordem < 0 { 9 - ordem } else { (14 - ordem).clamp(0, 10) } as usize);
    let (inteiro, resto) = s.split_once('.').unwrap_or((&s, ""));
    let mut r = String::new();
    for (i, c) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i) % 3 == 0 {
            r.push(milhar);
        }
        r.push(c);
    }
    let resto = resto.trim_end_matches('0');
    if !resto.is_empty() {
        r = format!("{r}{decimal}{resto}");
    }
    if v < 0.0 {
        r.insert(0, '-');
    }
    r
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn contas() {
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
            assert_eq!(calcular(t).as_deref(), Some(r), "{t}");
        }
    }

    #[test]
    fn cada_lingua_com_os_seus_sinais() {
        for (t, r) in [("1,500*2", "3,000"), ("1.500*2", "3"), ("1,234.56*2", "2,469.12"), ("1,5*2", "3"), ("10/4", "2.5"), ("15% of 300", "45"), ("15% von 300", "45")] {
            assert_eq!(calcular_com(t, (',', '.')).as_deref(), Some(r), "{t}");
        }
        let frances = |t| calcular_com(t, ('\u{202f}', ','));
        // O resultado volta a ser lido, também com o espaço comum que fica ao colar.
        for (t, r) in [("1000*1,5", "1\u{202f}500"), ("1\u{202f}500+1", "1\u{202f}501"), ("1 000 500,5 + 1", "1\u{202f}000\u{202f}501,5"), ("2 * 3", "6")] {
            assert_eq!(frances(t).as_deref(), Some(r), "{t}");
        }
        assert!(["2 3", "1 50+1", "1000 500+1", "2 3+1"].iter().all(|t| frances(t).is_none()));
    }

    #[test]
    fn o_que_nao_e_conta() {
        let muitos = [format!("{}1+1{}", "(".repeat(5000), ")".repeat(5000)), format!("1+{}1", "-".repeat(5000)), format!("1{}", "^1".repeat(5000))];
        let casos = [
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
        for t in casos.into_iter().chain(muitos.iter().map(String::as_str)) {
            assert_eq!(calcular(t), None, "{}", t.chars().take(30).collect::<String>());
        }
    }
}
