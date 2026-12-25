//! The optional login of the remote control: HTTP Basic, one user name and
//! one password. Only a hash of the password is kept.

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::error::{AppError, Result};

/// Longest name and password accepted, in bytes. Hashing is costly on
/// purpose, so nobody may hand it megabytes.
const MAX_LENGTH: usize = 256;

/// What a browser has to show: the user name and the hash of the password.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Login {
    pub enabled: bool,
    pub user: String,
    /// In the usual text form, which carries the salt. Empty: none is set.
    pub password_hash: String,
}

impl Login {
    /// Checks and hashes what the user entered.
    pub fn new(user: &str, password: &str) -> Result<Self> {
        let user = user.trim();
        // The colon separates name and password in the header.
        if user.is_empty()
            || user.contains(':')
            || user.len() > MAX_LENGTH
            || password.is_empty()
            || password.len() > MAX_LENGTH
        {
            return Err(AppError::BadLogin);
        }
        let password_hash = Argon2::default()
            .hash_password(password.as_bytes())
            .map_err(|error| AppError::Internal(error.to_string()))?
            .to_string();
        Ok(Self {
            enabled: true,
            user: user.to_string(),
            password_hash,
        })
    }

    pub fn is_set(&self) -> bool {
        !self.user.is_empty() && !self.password_hash.is_empty()
    }

    fn accepts(&self, header: &str) -> bool {
        let Some((user, password)) = credentials(header) else {
            return false;
        };
        if password.len() > MAX_LENGTH {
            return false;
        }
        // The password is checked in any case, so the time taken does not tell
        // whether the name was right.
        let password_fits = PasswordHash::new(&self.password_hash).is_ok_and(|hash| {
            Argon2::default()
                .verify_password(password.as_bytes(), &hash)
                .is_ok()
        });
        same(user.as_bytes(), self.user.as_bytes()) && password_fits
    }
}

/// Name and password out of an `Authorization` header.
fn credentials(header: &str) -> Option<(String, String)> {
    let (scheme, encoded) = header.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let text = String::from_utf8(STANDARD.decode(encoded.trim()).ok()?).ok()?;
    let (user, password) = text.split_once(':')?;
    Some((user.to_string(), password.to_string()))
}

/// Compares without stopping at the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |found, (x, y)| found | (x ^ y)) == 0
}

/// The login in force, and the header it accepted last: a page asks several
/// times a second, and hashing each time would keep the computer busy.
#[derive(Debug, Default)]
pub struct Gate {
    login: Login,
    accepted: Option<String>,
}

impl Gate {
    pub fn new(login: Login) -> Self {
        Self {
            login,
            accepted: None,
        }
    }

    pub fn login(&self) -> &Login {
        &self.login
    }

    /// Whether the header is let through without hashing; `None` if that
    /// takes a closer look with `check`.
    pub fn quick(&self, header: Option<&str>) -> Option<bool> {
        if !self.login.enabled {
            return Some(true);
        }
        let Some(header) = header else {
            return Some(false);
        };
        self.accepted
            .as_ref()
            .is_some_and(|known| same(known.as_bytes(), header.as_bytes()))
            .then_some(true)
    }

    /// Remembers a header that `login` accepted, unless the login has changed since.
    pub fn remember(&mut self, login: &Login, header: &str) {
        if self.login == *login {
            self.accepted = Some(header.to_string());
        }
    }
}

/// The slow check. Not a method of `Gate`, so that no lock is held meanwhile.
pub fn check(login: &Login, header: &str) -> bool {
    login.accepts(header)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(text: &str) -> String {
        format!("Basic {}", STANDARD.encode(text))
    }

    #[test]
    fn only_the_right_name_and_password_get_in() {
        let login = Login::new(" paul ", "geheim: ä").unwrap();
        assert!(!login.password_hash.contains("geheim"));
        assert!(login.accepts(&header("paul:geheim: ä")));
        for wrong in ["paul:geheim", "Paul:geheim: ä", "paul", ":", ""] {
            assert!(!login.accepts(&header(wrong)), "{wrong}");
        }
        assert!(!login.accepts("Bearer abc"));
        assert!(!login.accepts("Basic ###"));
    }

    #[test]
    fn unusable_entries_are_refused() {
        for (user, password) in [("", "x"), ("a:b", "x"), ("a", ""), ("a", &"x".repeat(257))] {
            assert!(matches!(
                Login::new(user, password),
                Err(AppError::BadLogin)
            ));
        }
    }

    #[test]
    fn a_login_without_a_password_lets_nobody_in() {
        let login = Login {
            enabled: true,
            user: "a".to_string(),
            password_hash: String::new(),
        };
        assert!(!login.accepts(&header("a:")));
    }

    #[test]
    fn the_gate_is_open_until_a_login_is_wanted() {
        assert_eq!(Gate::default().quick(None), Some(true));
        let login = Login::new("a", "b").unwrap();
        let mut gate = Gate::new(login.clone());
        let good = header("a:b");
        assert_eq!(gate.quick(None), Some(false));
        assert_eq!(gate.quick(Some(&good)), None);
        gate.remember(&login, &good);
        assert_eq!(gate.quick(Some(&good)), Some(true));
        assert_eq!(gate.quick(Some(&header("a:c"))), None);
        // An answer about a login that was replaced meanwhile does not count.
        let mut changed = Gate::new(Login::new("a", "neu").unwrap());
        changed.remember(&login, &good);
        assert_eq!(changed.quick(Some(&good)), None);
    }
}
