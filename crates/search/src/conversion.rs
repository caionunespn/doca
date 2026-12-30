//! Unit conversion: "10 km em milhas".
use crate::calc::{read, signs, write_out, Signs};
use crate::simplify;
use doca_i18n::t;

#[derive(Clone, Copy, PartialEq)]
enum Quantity {
    LengthUnit,
    Mass,
    Volume,
    Area,
    Speed,
    Time,
    InfoData,
    Temperature,
}
use Quantity::*;

/// Quantity, symbol, how much it is in the base unit, where its zero is and the names, already as `simplify` leaves
/// them.
type Unit = (Quantity, &'static str, f64, f64, &'static [&'static str]);

const UNITS: [Unit; 47] = [
    (LengthUnit, "mm", 0.001, 0.0, &["mm", "milimetro", "milimetros", "millimeter", "millimeters"]),
    (LengthUnit, "cm", 0.01, 0.0, &["cm", "centimetro", "centimetros", "centimeter", "centimeters"]),
    (LengthUnit, "m", 1.0, 0.0, &["m", "metro", "metros", "meter", "meters"]),
    (LengthUnit, "km", 1000.0, 0.0, &["km", "quilometro", "quilometros", "kilometer", "kilometers"]),
    (LengthUnit, "in", 0.0254, 0.0, &["in", "pol", "polegada", "polegadas", "inch", "inches"]),
    (LengthUnit, "ft", 0.3048, 0.0, &["ft", "pe", "pes", "foot", "feet"]),
    (LengthUnit, "yd", 0.9144, 0.0, &["yd", "jarda", "jardas", "yard", "yards"]),
    (LengthUnit, "mi", 1609.344, 0.0, &["mi", "milha", "milhas", "mile", "miles"]),
    (Mass, "mg", 1e-6, 0.0, &["mg", "miligrama", "miligramas", "milligram", "milligrams"]),
    (Mass, "g", 0.001, 0.0, &["g", "grama", "gramas", "gram", "grams"]),
    (Mass, "kg", 1.0, 0.0, &["kg", "kgs", "quilo", "quilos", "quilograma", "quilogramas", "kilo", "kilos", "kilogram", "kilograms"]),
    (Mass, "t", 1000.0, 0.0, &["t", "tonelada", "toneladas", "tonne", "tonnes"]),
    (Mass, "oz", 0.028349523125, 0.0, &["oz", "onca", "oncas", "ounce", "ounces"]),
    (Mass, "lb", 0.45359237, 0.0, &["lb", "lbs", "libra", "libras", "pound", "pounds"]),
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
    (Speed, "km/h", 1.0 / 3.6, 0.0, &["km h", "kmh", "kph"]),
    (Speed, "m/s", 1.0, 0.0, &["m s", "metros por segundo", "meters per second"]),
    (Speed, "mph", 0.44704, 0.0, &["mph", "mi h", "milhas por hora", "miles per hour"]),
    (Speed, "kn", 1852.0 / 3600.0, 0.0, &["kn", "no", "nos", "knot", "knots"]),
    (Time, "ms", 0.001, 0.0, &["ms", "milissegundo", "milissegundos", "millisecond", "milliseconds"]),
    (Time, "s", 1.0, 0.0, &["s", "seg", "segundo", "segundos", "second", "seconds"]),
    (Time, "min", 60.0, 0.0, &["min", "minuto", "minutos", "minute", "minutes"]),
    (Time, "h", 3600.0, 0.0, &["h", "hora", "horas", "hour", "hours"]),
    (Time, "d", 86400.0, 0.0, &["d", "dia", "dias", "day", "days"]),
    (Time, "sem", 604800.0, 0.0, &["semana", "semanas", "week", "weeks"]),
    // In steps of 1024, as Windows shows file sizes.
    (InfoData, "B", 1.0, 0.0, &["b", "byte", "bytes"]),
    (InfoData, "KB", 1024.0, 0.0, &["kb", "quilobyte", "quilobytes", "kilobyte", "kilobytes"]),
    (InfoData, "MB", 1048576.0, 0.0, &["mb", "mega", "megas", "megabyte", "megabytes"]),
    (InfoData, "GB", 1073741824.0, 0.0, &["gb", "giga", "gigas", "gigabyte", "gigabytes"]),
    (InfoData, "TB", 1099511627776.0, 0.0, &["tb", "tera", "teras", "terabyte", "terabytes"]),
    (InfoData, "bit", 0.125, 0.0, &["bit", "bits"]),
    (InfoData, "Kbit", 128.0, 0.0, &["kbit", "kbits"]),
    (InfoData, "Mbit", 131072.0, 0.0, &["mbit", "mbits", "megabit", "megabits"]),
    (InfoData, "Gbit", 134217728.0, 0.0, &["gbit", "gbits", "gigabit", "gigabits"]),
    (Temperature, "°C", 1.0, 0.0, &["c", "celsius", "graus celsius", "grau celsius", "graus", "degrees celsius"]),
    (Temperature, "°F", 5.0 / 9.0, -160.0 / 9.0, &["f", "fahrenheit", "graus fahrenheit", "grau fahrenheit", "degrees fahrenheit"]),
    (Temperature, "K", 1.0, -273.15, &["k", "kelvin"]),
];

fn unit(s: &str) -> Option<&'static Unit> {
    let s = simplify(s);
    UNITS.iter().find(|u| u.4.contains(&s.as_str()))
}

pub fn convert(text: &str) -> Option<String> {
    convert_with(text, signs())
}

fn convert_with(text: &str, signs: Signs) -> Option<String> {
    let text = text.trim().to_lowercase();
    let connectors: Vec<&str> = t("em para").split(' ').chain(["to", "in", "="]).collect();
    // "10 in in cm": a split may start on the space that closes the previous one, and the first may not be the right
    // one.
    let splits = |i: usize| connectors.iter().find_map(|l| Some((&text[..i], text[i + 1..].strip_prefix(l)?.strip_prefix(' ')?)));
    text.match_indices(' ').filter_map(|(i, _)| splits(i)).find_map(|(a, b)| from_to(a, b, signs))
}

fn from_to(de: &str, dest: &str, signs: Signs) -> Option<String> {
    let (signal, de) = de.strip_prefix(['-', '−']).map_or((1.0, de), |r| (-1.0, r.trim_start()));
    let joined = if signs.0 == '\u{202f}' { join_groups(de) } else { de.to_string() };
    let de = joined.as_str();
    let end = de.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')?;
    let (de, value, dest) = (unit(&de[end..])?, signal * read(&de[..end], signs.1 == ',')?, unit(dest)?);
    if de.0 != dest.0 || (value < 0.0 && de.0 != Temperature) {
        return None;
    }
    let v = (value * de.2 + de.3 - dest.3) / dest.2;
    // Six digits are enough, but the integer part is always kept whole.
    let homes = if v == 0.0 { 0 } else { (5 - v.abs().log10().floor() as i32).max(0) };
    let k = 10f64.powi(homes);
    Some(format!("{} {}", write_out((v * k).round() / k, signs), dest.1))
}

/// "1 500 m": where the space separates the thousands, it leaves.
fn join_groups(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    let thousand = |i: usize| i > 0 && matches!(c[i], ' ' | '\u{a0}' | '\u{202f}') && digit(i - 1) && (1..=3).all(|n| digit(i + n)) && !digit(i + 4);
    (0..c.len()).filter(|i| !thousand(*i)).map(|i| c[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts() {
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
            assert_eq!(convert(t).as_deref(), Some(r), "{t}");
        }
        assert_eq!(convert_with("1,500.5 m to km", (',', '.')).as_deref(), Some("1.5005 km"));
        for t in ["1 500 m to km", "1\u{202f}500 m to km", "1\u{a0}500 m to km", "1500 m to km"] {
            assert_eq!(convert_with(t, ('\u{202f}', ',')).as_deref(), Some("1,5 km"), "{t}");
        }
    }

    #[test]
    fn what_is_not_a_conversion() {
        for t in ["", "10 km", "km em milhas", "10 km em kg", "10 em casa", "foto em pdf", "-3 km em m", "10 xyz em km", " em "] {
            assert_eq!(convert(t), None, "{t}");
        }
    }

    #[test]
    fn no_name_stands_for_two_units() {
        let names: Vec<_> = UNITS.iter().flat_map(|u| u.4).collect();
        for (i, n) in names.iter().enumerate() {
            assert!(!names[..i].contains(n) && simplify(n) == **n, "{n}");
        }
    }
}
