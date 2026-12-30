//! Finds a sign-in code in the text of a notification. Nothing is stored: whoever calls shows it and forgets it.

/// Words that come with a code, in the languages Doca speaks.
const WORDS: [&str; 30] = [
    "código",
    "codigo",
    "code",
    "codes",
    "otp",
    "2fa",
    "pin",
    "token",
    "senha",
    "passcode",
    "verificação",
    "verificacao",
    "verification",
    "verificación",
    "vérification",
    "verifizierung",
    "bestätigungscode",
    "sicherheitscode",
    "einmalcode",
    "anmeldecode",
    "認証",
    "確認コード",
    "コード",
    "验证码",
    "驗證碼",
    "校验码",
    "动态码",
    "인증",
    "코드",
    "contraseña",
];
/// These use the same words for a number that opens nothing.
const OTHERS: [&str; 14] = ["promo", "cupom", "cupón", "coupon", "gutschein", "desconto", "discount", "rastreio", "rastreamento", "tracking", "qr code", "postal", "zip code", "クーポン"];

/// The code, only with its digits: 4 to 8 in a row, or two groups of 3 or 4 with a space or a dash in between.
pub fn login_code(text: &str) -> Option<String> {
    let text = text.to_lowercase();
    if OTHERS.iter().any(|w| text.contains(w)) {
        return None;
    }
    let c: Vec<char> = text.chars().collect();
    let words: Vec<usize> = WORDS.iter().flat_map(|w| places(&c, w)).collect();
    if words.is_empty() {
        return None;
    }
    let far = |i: usize| words.iter().map(|w| w.abs_diff(i)).min().unwrap_or(usize::MAX);
    let ends = |c: &char| matches!(c, '.' | '!' | '?' | ';' | '。' | '！' | '？' | '；');
    let apart = |i: usize| !words.iter().any(|&w| !c[w.min(i)..w.max(i)].iter().any(ends));
    // The sentence that speaks of the code counts first: the other may have a phone or a reference. Six digits is what
    // nearly everyone sends; among equals, the one closest to the word.
    numbers(&c).into_iter().min_by_key(|(i, n)| (apart(*i), n.len() != 6, far(*i))).map(|(_, n)| n)
}

/// Where the word is, whole: `pin` isn't in `shopping`. Ideograms have no space around them.
fn places(text: &[char], word: &str) -> Vec<usize> {
    let w: Vec<char> = word.chars().collect();
    let latin = w[0].is_ascii_alphanumeric();
    let letter = |c: Option<&char>| latin && c.is_some_and(|c| c.is_alphanumeric());
    let whole = |i: usize| !letter(i.checked_sub(1).and_then(|j| text.get(j))) && !letter(text.get(i + w.len()));
    text.windows(w.len()).enumerate().filter(|(i, v)| *v == w && whole(*i)).map(|(i, _)| i).collect()
}

/// The numbers that could be a code, with their position.
fn numbers(c: &[char]) -> Vec<(usize, String)> {
    // The runs of digits, by start and end.
    let mut runs: Vec<(usize, usize)> = vec![];
    for (i, _) in c.iter().enumerate().filter(|(_, c)| c.is_ascii_digit()) {
        match runs.last_mut() {
            Some(r) if r.1 == i => r.1 = i + 1,
            _ => runs.push((i, i + 1)),
        }
    }
    let at = |i: usize| c.get(i).copied().unwrap_or(' ');
    let before = |i: usize| i.checked_sub(1).map_or(' ', at);
    let digits = |r: (usize, usize)| c[r.0..r.1].iter().collect::<String>();
    let joined = |a: (usize, usize), b: (usize, usize)| b.0 == a.1 + 1 && matches!(at(a.1), ' ' | '-');
    let mut v = vec![];
    let mut i = 0;
    while i < runs.len() {
        // Everything a space or a dash holds together: a phone or a card has more than two groups.
        let n = 1 + (i + 1..runs.len()).take_while(|j| joined(runs[*j - 1], runs[*j])).count();
        let group = &runs[i..i + n];
        i += n;
        let (start, end) = (group[0].0, group[n - 1].1);
        // Money, a date, a time, a percentage, a decimal or part of a word.
        let glued = |c: char, more: char| matches!(c, '/' | ':' | '%' | '$' | '€' | '£' | '¥' | '₩' | '+' | '*' | '#' | '@' | '_') || matches!(c, '.' | ',') && more.is_ascii_digit();
        let money = start > 1 && before(start) == ' ' && matches!(at(start - 2), '$' | '€' | '£' | '¥' | '₩');
        let hangs = before(start).is_ascii_alphanumeric() || at(end).is_ascii_alphanumeric();
        let edge = start.checked_sub(2).map_or(' ', at);
        if money || hangs || glued(at(end), at(end + 1)) && at(end) != ':' || glued(before(start), edge) && before(start) != ':' || before(start) == ':' && edge.is_ascii_digit() {
            continue;
        }
        let size = |r: &(usize, usize)| r.1 - r.0;
        match group {
            [r] if (4..=8).contains(&size(r)) => v.push((start, digits(*r))),
            [a, b] if size(a) == size(b) && (3..=4).contains(&size(a)) => v.push((start, digits(*a) + &digits(*b))),
            _ => {}
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::login_code;

    #[test]
    fn finds_the_code_in_each_language() {
        for (text, code) in [
            ("Google\nG-482913 é seu código de verificação do Google.", "482913"),
            ("Seu código é 1234. Não compartilhe.", "1234"),
            ("Your verification code is 1234. Reference: 987654", "1234"),
            ("Your code for order 1234 is 482913", "482913"),
            ("Account 1234 verification code\n482913", "482913"),
            ("Código de acesso\nUse 482913 em até 5 minutos", "482913"),
            ("Your WhatsApp code: 123-456", "123456"),
            ("Use 987 654 as your verification code", "987654"),
            ("Tu código de acceso: 55443322", "55443322"),
            ("Votre code est 778899.", "778899"),
            ("Ihr Bestätigungscode lautet 004512", "004512"),
            ("認証コードは123456です", "123456"),
            ("【支付宝】验证码：654321，请勿泄露", "654321"),
            ("인증번호 [334455]를 입력하세요", "334455"),
            ("Cartão final 4321: seu código é 887766, válido até 14:35", "887766"),
        ] {
            assert_eq!(login_code(text).as_deref(), Some(code), "{text}");
        }
    }

    #[test]
    fn leaves_other_numbers_alone() {
        for text in [
            "Compra aprovada de R$ 1500,00 no cartão final 4321",
            "Ana\nme liga no 99887 1234",
            "Seu código de rastreio: 12345678",
            "Use o código promo 4455 e ganhe desconto",
            "Shopping 4567 aberto",
            "Pin: hoje às 14:3012/2026",
            "token usado em 12/2026 às 10:4500",
            "Seu código expira em 5 minutos",
            "Code review 11 98877 6655",
            "",
        ] {
            assert_eq!(login_code(text), None, "{text}");
        }
    }
}
