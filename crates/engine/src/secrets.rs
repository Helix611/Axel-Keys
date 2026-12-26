//! Text that must never be corrected, learned or stored, judged by its shape alone.

pub fn looks_secret(chunk: &str) -> bool {
    let s = chunk.trim_matches(|c: char| matches!(c, '(' | ')' | '"' | '«' | '»' | ',' | '!' | '?' | ';'));
    let n = s.chars().count();
    let (mut digits, mut lower, mut upper, mut signs) = (0, 0, 0, 0);
    for c in s.chars() {
        if c.is_ascii_digit() {
            digits += 1
        } else if c.is_lowercase() {
            lower += 1
        } else if c.is_uppercase() {
            upper += 1
        } else if !matches!(c, '-' | '\'' | '’' | '.' | ':' | '…') {
            signs += 1
        }
    }
    let letters = lower + upper;
    if digits >= 4 || s.contains('@') || s.contains("://") || s.contains('\\') {
        return true;
    }
    if digits > 0 && letters > 0 && n >= 5 {
        return true;
    }
    if signs > 0
        && letters > 0
        && n >= 6
        && s.chars()
            .any(|c| matches!(c, '_' | '$' | '%' | '^' | '&' | '*' | '#' | '=' | '+' | '!' | '?' | '/' | '~' | '|'))
    {
        return true;
    }
    // camelCase mixes such as tokens: several switches from lower to upper case.
    let humps = s.chars().zip(s.chars().skip(1)).filter(|(a, b)| a.is_lowercase() && b.is_uppercase()).count();
    humps >= 2 || letters > 0 && n > 34
}

#[cfg(test)]
mod tests {
    use super::looks_secret;
    #[test]
    fn shapes() {
        for s in [
            "4111111111111111",
            "hunter2pass",
            "Tr0ub4dor&3",
            "sk-ant-api03-abc",
            "a@b.ru",
            "my_pass!word",
            "aBcDeFgH",
            "4921",
        ] {
            assert!(looks_secret(s), "{s}");
        }
        for s in ["привет", "Привет!", "как-нибудь", "don't", "12", "ПРИВЕТ", "wait...", "iPhone"]
        {
            assert!(!looks_secret(s), "{s}");
        }
    }
}
