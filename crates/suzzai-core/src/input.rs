//! Cleans and checks text that people type. Errors are ready to show them.

const NOTE_MAX: usize = 2000;
const NAME_MAX: usize = 80;
const EMAIL_MAX: usize = 254;
const PASSWORD_MIN: usize = 10;
const PASSWORD_MAX: usize = 200;

type Checked = Result<String, &'static str>;

pub fn name(value: &str) -> Checked {
    let name = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        Err("Enter a name.")
    } else if name.chars().count() > NAME_MAX {
        Err("Use 80 characters or fewer.")
    } else if name.chars().any(char::is_control) {
        Err("Remove the special characters.")
    } else {
        Ok(name)
    }
}

/// Lowercases, so that one address can't have two accounts.
pub fn email(value: &str) -> Checked {
    let email = value.trim().to_lowercase();
    let valid = email.len() <= EMAIL_MAX
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        });
    if valid {
        Ok(email)
    } else {
        Err("Enter a valid email address.")
    }
}

pub fn new_password(value: &str) -> Result<(), &'static str> {
    match value.chars().count() {
        ..PASSWORD_MIN => Err("Use at least 10 characters."),
        PASSWORD_MIN..=PASSWORD_MAX => Ok(()),
        _ => Err("Use 200 characters or fewer."),
    }
}

/// An optional explanation. Line breaks are fine.
pub fn note(value: &str) -> Result<&str, &'static str> {
    let note = value.trim();
    if note.chars().count() > NOTE_MAX {
        Err("Use 2,000 characters or fewer.")
    } else if note.contains('\0') {
        Err("Remove the special characters.")
    } else {
        Ok(note)
    }
}

/// Turns a name into the part of a URL that identifies an organization.
pub fn slug(name: &str) -> String {
    let words: Vec<String> = name
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    let mut slug = words.join("-");
    slug.truncate(40);
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { "org" } else { slug }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_tidied() {
        assert_eq!(name("  Ada   Lovelace "), Ok("Ada Lovelace".into()));
        assert!(name(" \n ").is_err());
        assert!(name(&"x".repeat(81)).is_err());
        assert!(name("bell\u{7}").is_err());
    }

    #[test]
    fn emails_are_normalized() {
        assert_eq!(email(" Ada@Example.COM "), Ok("ada@example.com".into()));
        for bad in ["", "ada", "@x", "ada@", "a@b@c", "a b@c"] {
            assert!(email(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn passwords_have_length_limits() {
        assert!(new_password("ninechars").is_err());
        assert!(new_password("ten chars!").is_ok());
        assert!(new_password(&"x".repeat(201)).is_err());
    }

    #[test]
    fn slugs_are_url_safe() {
        assert_eq!(slug("Acme, Inc."), "acme-inc");
        assert_eq!(slug("日本"), "org");
        assert!(slug(&"ab ".repeat(40)).len() <= 40);
    }
}
