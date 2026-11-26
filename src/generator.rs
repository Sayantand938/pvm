//! Random password generation.

use rand::RngExt;

use crate::error::{Error, Result};

pub const MIN_LENGTH: usize = 8;
pub const MAX_LENGTH: usize = 256;

/// Characters that are easy to confuse in most fonts.
const AMBIGUOUS: &[char] = &['I', 'l', '1', 'O', '0', 'o'];

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub length: usize,
    pub symbols: bool,
    pub avoid_ambiguous: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            length: 24,
            symbols: true,
            avoid_ambiguous: false,
        }
    }
}

impl Options {
    pub fn validate(&self) -> Result<()> {
        if !(MIN_LENGTH..=MAX_LENGTH).contains(&self.length) {
            return Err(Error::usage(format!(
                "password length must be between {MIN_LENGTH} and {MAX_LENGTH}"
            )));
        }
        Ok(())
    }
}

/// Generate a password guaranteed to contain at least one character from every
/// enabled class.
pub fn generate(options: &Options) -> Result<String> {
    options.validate()?;
    let classes = classes(options);
    if options.length < classes.len() {
        return Err(Error::usage("length is too short for the selected classes"));
    }

    let mut rng = rand::rng();
    let mut out: Vec<char> = classes
        .iter()
        .map(|class| class[rng.random_range(0..class.len())])
        .collect();

    let pool: Vec<char> = classes.iter().flatten().copied().collect();
    while out.len() < options.length {
        out.push(pool[rng.random_range(0..pool.len())]);
    }

    // Fisher-Yates so the guaranteed characters are not always at the front.
    for i in (1..out.len()).rev() {
        let j = rng.random_range(0..=i);
        out.swap(i, j);
    }

    Ok(out.into_iter().collect())
}

/// Shannon entropy of the generated password, in bits.
pub fn entropy_bits(options: &Options) -> f64 {
    let pool: usize = classes(options).iter().map(Vec::len).sum();
    if pool == 0 {
        0.0
    } else {
        options.length as f64 * (pool as f64).log2()
    }
}

fn classes(options: &Options) -> Vec<Vec<char>> {
    let mut lower: Vec<char> = "abcdefghijklmnopqrstuvwxyz".chars().collect();
    let mut upper: Vec<char> = "ABCDEFGHIJKLMNOPQRSTUVWXYZ".chars().collect();
    let mut digits: Vec<char> = "0123456789".chars().collect();
    let mut symbols: Vec<char> = "!@#$%^&*()-_=+[]{};:,.?/".chars().collect();

    if options.avoid_ambiguous {
        for class in [&mut lower, &mut upper, &mut digits, &mut symbols] {
            class.retain(|c| !AMBIGUOUS.contains(c));
        }
    }

    let mut out = vec![lower, upper, digits];
    if options.symbols {
        out.push(symbols);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_length() {
        for length in [8, 16, 24, 64, 256] {
            let password = generate(&Options {
                length,
                ..Options::default()
            })
            .unwrap();
            assert_eq!(password.chars().count(), length);
        }
    }

    #[test]
    fn includes_every_enabled_class() {
        for _ in 0..32 {
            let password = generate(&Options::default()).unwrap();
            assert!(password.chars().any(|c| c.is_ascii_lowercase()));
            assert!(password.chars().any(|c| c.is_ascii_uppercase()));
            assert!(password.chars().any(|c| c.is_ascii_digit()));
            assert!(password.chars().any(|c| !c.is_ascii_alphanumeric()));
        }
    }

    #[test]
    fn honors_exclusions() {
        for _ in 0..32 {
            let no_symbols = generate(&Options {
                symbols: false,
                ..Options::default()
            })
            .unwrap();
            assert!(no_symbols.chars().all(|c| c.is_ascii_alphanumeric()));

            let unambiguous = generate(&Options {
                avoid_ambiguous: true,
                ..Options::default()
            })
            .unwrap();
            assert!(!unambiguous.chars().any(|c| AMBIGUOUS.contains(&c)));
        }
    }

    #[test]
    fn rejects_bad_lengths() {
        assert!(
            generate(&Options {
                length: 4,
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            generate(&Options {
                length: 1000,
                ..Default::default()
            })
            .is_err()
        );
    }

    #[test]
    fn passwords_differ() {
        let a = generate(&Options::default()).unwrap();
        let b = generate(&Options::default()).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn entropy_grows_with_length() {
        let short = entropy_bits(&Options {
            length: 12,
            ..Default::default()
        });
        let long = entropy_bits(&Options {
            length: 24,
            ..Default::default()
        });
        assert!(long > short);
        // 12 chars from a pool of 26+26+10+24 characters.
        assert!((short - 12.0 * 86f64.log2()).abs() < 0.001);
    }
}
