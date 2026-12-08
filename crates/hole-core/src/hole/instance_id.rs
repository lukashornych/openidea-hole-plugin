//! Sandbox instance IDs in the format Hole accepts for `--instance-id`: exactly 6 characters of
//! `[a-z0-9]` (`instanceIDLength` and `instanceIDAlphabet` in Hole's `internal/hostenv`).
//!
//! Uniqueness is not checked here: Hole rejects an ID that is already in use and the caller generates
//! another one.

/// Length of an instance ID.
pub const LENGTH: usize = 6;
/// The characters an instance ID consists of.
pub const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyz0123456789";

/// Generates an instance ID. `random_below(n)` returns a uniformly random number in `0..n`; the caller
/// supplies it from a cryptographic source (the component has no randomness of its own in `std`).
pub fn generate(mut random_below: impl FnMut(usize) -> usize) -> String {
    let alphabet = ALPHABET.as_bytes();
    (0..LENGTH)
        .map(|_| char::from(alphabet[random_below(alphabet.len()) % alphabet.len()]))
        .collect()
}

/// Whether the value is a well-formed instance ID.
pub fn is_valid(id: &str) -> bool {
    id.len() == LENGTH
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// A seeded xorshift, enough to drive the generator in tests.
    fn seeded(mut state: u64) -> impl FnMut(usize) -> usize {
        move |n| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        }
    }

    #[test]
    fn generates_six_lowercase_alphanumeric_characters() {
        let mut random = seeded(42);
        for _ in 0..20 {
            let id = generate(&mut random);
            assert_eq!(id.len(), 6);
            assert!(is_valid(&id), "{id}");
        }
    }

    #[test]
    fn uses_the_whole_alphabet_and_is_deterministic_for_a_seed() {
        let mut random = seeded(42);
        let seen: HashSet<char> = (0..2_000)
            .flat_map(|_| generate(&mut random).chars().collect::<Vec<_>>())
            .collect();
        assert_eq!(seen.len(), ALPHABET.len());
        assert_eq!(generate(seeded(7)), generate(seeded(7)));
        assert_eq!(generate(|_| 0), "aaaaaa");
        assert_eq!(generate(|n| n - 1), "999999");
    }

    #[test]
    fn validation() {
        assert!(is_valid("r8tq2c"));
        assert!(!is_valid(""));
        assert!(!is_valid("r8tq2"));
        assert!(!is_valid("r8tq2cc"));
        assert!(!is_valid("R8TQ2C"));
        assert!(!is_valid("r8-q2c"));
        assert!(!is_valid("r8tq2č"));
    }
}
