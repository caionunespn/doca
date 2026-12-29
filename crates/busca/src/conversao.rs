//! Conversão de unidades: "10 km em milhas".
use crate::conta::{escrever, ler, sinais, Sinais};
use crate::simples;
use doca_idioma::t;

#[derive(Clone, Copy, PartialEq)]
enum Grandeza {
    Comprimento,
    Massa,
    Volume,
    Area,
    Velocidade,
    Tempo,
    Dados,
    Temperatura,
}
use Grandeza::*;

/// Grandeza, símbolo, quanto vale na unidade de base, onde fica o zero dela e os nomes, já como `simples` os deixa.
type Unidade = (Grandeza, &'static str, f64, f64, &'static [&'static str]);

const UNIDADES: [Unidade; 47] = [
    (Comprimento, "mm", 0.001, 0.0, &["mm", "milimetro", "milimetros", "millimeter", "millimeters"]),
    (Comprimento, "cm", 0.01, 0.0, &["cm", "centimetro", "centimetros", "centimeter", "centimeters"]),
    (Comprimento, "m", 1.0, 0.0, &["m", "metro", "metros", "meter", "meters"]),
    (Comprimento, "km", 1000.0, 0.0, &["km", "quilometro", "quilometros", "kilometer", "kilometers"]),
    (Comprimento, "in", 0.0254, 0.0, &["in", "pol", "polegada", "polegadas", "inch", "inches"]),
    (Comprimento, "ft", 0.3048, 0.0, &["ft", "pe", "pes", "foot", "feet"]),
    (Comprimento, "yd", 0.9144, 0.0, &["yd", "jarda", "jardas", "yard", "yards"]),
    (Comprimento, "mi", 1609.344, 0.0, &["mi", "milha", "milhas", "mile", "miles"]),
    (Massa, "mg", 1e-6, 0.0, &["mg", "miligrama", "miligramas", "milligram", "milligrams"]),
    (Massa, "g", 0.001, 0.0, &["g", "grama", "gramas", "gram", "grams"]),
    (Massa, "kg", 1.0, 0.0, &["kg", "kgs", "quilo", "quilos", "quilograma", "quilogramas", "kilo", "kilos", "kilogram", "kilograms"]),
    (Massa, "t", 1000.0, 0.0, &["t", "tonelada", "toneladas", "tonne", "tonnes"]),
    (Massa, "oz", 0.028349523125, 0.0, &["oz", "onca", "oncas", "ounce", "ounces"]),
    (Massa, "lb", 0.45359237, 0.0, &["lb", "lbs", "libra", "libras", "pound", "pounds"]),
    (Volume, "ml", 0.001, 0.0, &["ml", "mililitro", "mililitros", "milliliter", "milliliters"]),
    (Volume, "l", 1.0, 0.0, &["l", "litro", "litros", "liter", "liters"]),
    (Volume, "m³", 1000.0, 0.0, &["m3", "m³", "metro cubico", "metros cubicos", "cubic meter", "cubic meters"]),
    (Volume, "gal", 3.785411784, 0.0, &["gal", "galao", "galoes", "gallon", "gallons"]),
    (Volume, "fl oz", 0.0295735295625, 0.0, &["fl oz", "onca liquida", "oncas liquidas", "fluid ounce", "fluid ounces"]),
    (Volume, "cup", 0.2365882365, 0.0, &["xicara", "xicaras", "cup", "cups"]),
    (Area, "m²", 1.0, 0.0, &["m2", "m²", "metro quadrado", "metros quadrados", "square meter", "square meters"]),
    (Area, "km²", 1e6, 0.0, &["km2", "km²", "quilometro quadrado", "quilometros quadrados", "square kilometer", "square kilometers"]),
    (Area, "ha", 1e4, 0.0, &["ha", "hectare", "hectares"]),
    (Area, "ac", 4046.8564224, 0.0, &["ac", "acre", "acres"]),
    (Area, "ft²", 0.09290304, 0.0, &["ft2", "ft²", "pe quadrado", "pes quadrados", "square foot", "square feet"]),
    (Velocidade, "km/h", 1.0 / 3.6, 0.0, &["km h", "kmh", "kph"]),
    (Velocidade, "m/s", 1.0, 0.0, &["m s", "metros por segundo", "meters per second"]),
    (Velocidade, "mph", 0.44704, 0.0, &["mph", "mi h", "milhas por hora", "miles per hour"]),
    (Velocidade, "kn", 1852.0 / 3600.0, 0.0, &["kn", "no", "nos", "knot", "knots"]),
    (Tempo, "ms", 0.001, 0.0, &["ms", "milissegundo", "milissegundos", "millisecond", "milliseconds"]),
    (Tempo, "s", 1.0, 0.0, &["s", "seg", "segundo", "segundos", "second", "seconds"]),
    (Tempo, "min", 60.0, 0.0, &["min", "minuto", "minutos", "minute", "minutes"]),
    (Tempo, "h", 3600.0, 0.0, &["h", "hora", "horas", "hour", "hours"]),
    (Tempo, "d", 86400.0, 0.0, &["d", "dia", "dias", "day", "days"]),
    (Tempo, "sem", 604800.0, 0.0, &["semana", "semanas", "week", "weeks"]),
    // De 1024 em 1024, como o Windows mostra o tamanho dos arquivos.
    (Dados, "B", 1.0, 0.0, &["b", "byte", "bytes"]),
    (Dados, "KB", 1024.0, 0.0, &["kb", "quilobyte", "quilobytes", "kilobyte", "kilobytes"]),
    (Dados, "MB", 1048576.0, 0.0, &["mb", "mega", "megas", "megabyte", "megabytes"]),
    (Dados, "GB", 1073741824.0, 0.0, &["gb", "giga", "gigas", "gigabyte", "gigabytes"]),
    (Dados, "TB", 1099511627776.0, 0.0, &["tb", "tera", "teras", "terabyte", "terabytes"]),
    (Dados, "bit", 0.125, 0.0, &["bit", "bits"]),
    (Dados, "Kbit", 128.0, 0.0, &["kbit", "kbits"]),
    (Dados, "Mbit", 131072.0, 0.0, &["mbit", "mbits", "megabit", "megabits"]),
    (Dados, "Gbit", 134217728.0, 0.0, &["gbit", "gbits", "gigabit", "gigabits"]),
    (Temperatura, "°C", 1.0, 0.0, &["c", "celsius", "graus celsius", "grau celsius", "graus", "degrees celsius"]),
    (Temperatura, "°F", 5.0 / 9.0, -160.0 / 9.0, &["f", "fahrenheit", "graus fahrenheit", "grau fahrenheit", "degrees fahrenheit"]),
    (Temperatura, "K", 1.0, -273.15, &["k", "kelvin"]),
];

fn unidade(s: &str) -> Option<&'static Unidade> {
    let s = simples(s);
    UNIDADES.iter().find(|u| u.4.contains(&s.as_str()))
}

pub fn converter(texto: &str) -> Option<String> {
    converter_com(texto, sinais())
}

fn converter_com(texto: &str, sinais: Sinais) -> Option<String> {
    let texto = texto.trim().to_lowercase();
    let ligam: Vec<&str> = t("em para").split(' ').chain(["to", "in", "="]).collect();
    // "10 in in cm": uma divisão pode começar no espaço que fecha a anterior, e a primeira pode não ser a certa.
    let divide = |i: usize| ligam.iter().find_map(|l| Some((&texto[..i], texto[i + 1..].strip_prefix(l)?.strip_prefix(' ')?)));
    texto.match_indices(' ').filter_map(|(i, _)| divide(i)).find_map(|(a, b)| de_para(a, b, sinais))
}

fn de_para(de: &str, para: &str, sinais: Sinais) -> Option<String> {
    let (sinal, de) = de.strip_prefix(['-', '−']).map_or((1.0, de), |r| (-1.0, r.trim_start()));
    let fim = de.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')?;
    let (de, valor, para) = (unidade(&de[fim..])?, sinal * ler(&de[..fim], sinais.1 == ',')?, unidade(para)?);
    if de.0 != para.0 || (valor < 0.0 && de.0 != Temperatura) {
        return None;
    }
    let v = (valor * de.2 + de.3 - para.3) / para.2;
    // Seis algarismos bastam, mas a parte inteira fica sempre completa.
    let casas = if v == 0.0 { 0 } else { (5 - v.abs().log10().floor() as i32).max(0) };
    let k = 10f64.powi(casas);
    Some(format!("{} {}", escrever((v * k).round() / k, sinais), para.1))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn converte() {
        for (t, r) in [
            ("10 km em milhas", "6,21371 mi"),
            ("10km to mi", "6,21371 mi"),
            ("10 in in cm", "25,4 cm"),
            ("10 cm in in", "3,93701 in"),
            ("1.500 m para km", "1,5 km"),
            ("100 °C em °F", "212 °F"),
            ("-40 c em f", "-40 °F"),
            ("0 k em celsius", "-273,15 °C"),
            ("100 km/h em m/s", "27,7778 m/s"),
            ("2 GB em MB", "2.048 MB"),
            ("1 xícara em ml", "236,588 ml"),
            ("3 pés em metros", "0,9144 m"),
            ("0 kg em lb", "0 lb"),
            ("1234567 m em cm", "123.456.700 cm"),
        ] {
            assert_eq!(converter(t).as_deref(), Some(r), "{t}");
        }
        assert_eq!(converter_com("1,500.5 m to km", (',', '.')).as_deref(), Some("1.5005 km"));
    }

    #[test]
    fn o_que_nao_e_conversao() {
        for t in ["", "10 km", "km em milhas", "10 km em kg", "10 em casa", "foto em pdf", "-3 km em m", "10 xyz em km", " em "] {
            assert_eq!(converter(t), None, "{t}");
        }
    }

    #[test]
    fn nenhum_nome_vale_por_duas_unidades() {
        let nomes: Vec<_> = UNIDADES.iter().flat_map(|u| u.4).collect();
        for (i, n) in nomes.iter().enumerate() {
            assert!(!nomes[..i].contains(n) && simples(n) == **n, "{n}");
        }
    }
}
