//! Recipient and sender checks. Everything that reaches a mail header passes through here first, so a line break
//! (header injection) or a second address cannot get in, whatever the mail library would accept.
use crate::bad;
use atlas_errors::ApiError;
use lettre::Address;

/// One bare address (`name@example.com`): no display name, no spaces, no control characters, no list or quoting syntax.
pub fn parse(s: &str, what: &str) -> Result<Address, ApiError> {
    // Only plain spaces around a pasted address are forgiven; a line break anywhere is refused.
    let s = s.trim_matches(' ');
    let ok = !s.is_empty()
        && s.len() <= 254
        && s.matches('@').count() == 1
        && !s
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "<>\",;\\()[]:".contains(c));
    if !ok {
        return Err(bad(format!("{what} is not a valid e-mail address")));
    }
    s.parse::<Address>()
        .map_err(|_| bad(format!("{what} is not a valid e-mail address")))
}

/// A list of recipients, 0 to `max`, each valid and none twice.
pub fn parse_list(v: &[String], what: &str, max: usize) -> Result<Vec<String>, ApiError> {
    if v.len() > max {
        return Err(bad(format!("{what}: at most {max} addresses")));
    }
    let mut out: Vec<String> = Vec::new();
    for s in v {
        let a = parse(s, what)?.to_string();
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&a)) {
            out.push(a);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_addresses() {
        assert_eq!(
            parse(" a.b+c@example.com ", "to").unwrap().to_string(),
            "a.b+c@example.com"
        );
    }

    #[test]
    fn refuses_header_injection_and_odd_syntax() {
        for bad in [
            "a@example.com\r\nBcc: x@evil.test",
            "a@example.com\nBcc: x@evil.test",
            "a@exa\rmple.com",
            "a@example.com\0",
            "a@example.com, b@example.com",
            "Name <a@example.com>",
            "\"a b\"@example.com",
            "a b@example.com",
            "a@b@example.com",
            "no-at-sign",
            "",
        ] {
            assert!(parse(bad, "to").is_err(), "{bad:?}");
        }
    }

    #[test]
    fn list_dedupes_and_caps() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse_list(&l(&["a@x.com", "A@X.com"]), "to", 5)
                .unwrap()
                .len(),
            1
        );
        assert!(parse_list(&l(&["a@x.com", "b@x.com"]), "to", 1).is_err());
    }
}
