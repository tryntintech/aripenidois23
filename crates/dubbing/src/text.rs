//! Text clean-up shared by the readers: whitespace, reference marks, accents and the wiki's
//! "unknown" markers.

use std::sync::LazyLock;

use regex::Regex;

static REF: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\[\s*\d*\s*\]").ok());
static DOUBT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\s*[(\[]\s*\?+\s*[)\]]").ok());
static TRAIL_Q: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\s+\?+(\s*(/|$))").ok());

fn replace(re: &LazyLock<Option<Regex>>, s: &str, with: &str) -> String {
    match re.as_ref() {
        Some(r) => r.replace_all(s, with).into_owned(),
        None => s.to_string(),
    }
}

/// Footnote marks (`[1]`, `[ ]`) out, runs of whitespace as one space, trimmed.
pub fn clean(s: &str) -> String {
    replace(&REF, s, "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One character without its accent, lower-cased: enough for Portuguese, Spanish, French and
/// the Latin names a dubbing wiki uses.
fn fold_char(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'ā' | 'Ā' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' | 'ē' | 'Ē' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' | 'ī' | 'Ī' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' | 'ō' | 'Ō' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' | 'ū' | 'Ū' => 'u',
        'ç' | 'Ç' => 'c',
        'ñ' | 'Ñ' => 'n',
        'ý' | 'ÿ' | 'Ý' => 'y',
        other => other.to_lowercase().next().unwrap_or(other),
    }
}

/// [`clean`], lower-cased and without accents: the form labels and names are compared in.
pub fn norm(s: &str) -> String {
    clean(s).chars().map(fold_char).collect()
}

/// A name without the wiki's doubt marks: `Alice Lieban (?)` → `Alice Lieban`.
pub fn clean_name(s: &str) -> String {
    let s = replace(&DOUBT, s, " ");
    let s = replace(&TRAIL_Q, &s, "$1");
    clean(&s)
}

/// Whether a value says "nothing known": `?`, `N/A`, `Por Confirmar`, a dash…
pub fn not_available(v: &str) -> bool {
    let n = norm(v);
    n.is_empty()
        || n.chars().all(|c| c == '?' || c == '-' || c == '—')
        || matches!(n.as_str(), "n/a" | "na" | "por confirmar" | "a confirmar" | "nao informado" | "nao informada" | "desconhecido" | "desconhecida")
}

/// Whether a voice credit is a placeholder rather than a person.
pub fn unknown_voice(v: &str) -> bool {
    let n = norm(v);
    not_available(v)
        || n.starts_with("por identificar")
        || n.starts_with("nao confirmad")
        || n.starts_with("nao identificad")
        || matches!(n.as_str(), "a definir" | "indefinido" | "indefinida" | "sem dublador")
}

/// Percent-decoding of a URL path (`%C3%A1` → `á`); a broken escape is kept as written.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Percent-encoding for a query value.
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The ordinal in front of a label: `2ª Direção` → 2, `1º Estúdio` → 1.
pub fn leading_ordinal(label: &str) -> Option<u32> {
    let n = norm(label);
    let digits: String = n.chars().take_while(char::is_ascii_digit).collect();
    let rest = &n[digits.len()..];
    if digits.is_empty() || !rest.trim_start().starts_with(['ª', 'º', '°', 'a', 'o', '.']) {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_marks_but_keep_their_spelling() {
        assert_eq!(clean_name("Alice Lieban (?)"), "Alice Lieban");
        assert_eq!(clean("Reginaldo  Primo [1]"), "Reginaldo Primo");
        assert_eq!(norm("Mídia P"), "midia p");
        assert_eq!(percent_decode("Taxi_Driver:_Motorista_de_T%C3%A1xi"), "Taxi_Driver:_Motorista_de_Táxi");
        assert_eq!(leading_ordinal("2ª Direção de Dublagem"), Some(2));
        assert_eq!(leading_ordinal("Direção"), None);
        assert!(not_available("Por Confirmar") && not_available("?") && !not_available("BKS"));
    }
}
