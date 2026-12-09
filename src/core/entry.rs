use crate::libs::lockfile;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Changes {
    Both,
    Ciphertext,
    Plaintext,
    Unchanged,
    Unrecorded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    CiphertextOnly,
    Missing,
    Pair(Changes),
    PlaintextOnly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EncryptDecision {
    BothChanged,
    CiphertextChanged,
    Encrypt,
    MissingPlaintext,
    Unchanged,
    Unrecorded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecryptDecision {
    BothChanged,
    Decrypt,
    MissingCiphertext,
    PlaintextChanged,
    Unchanged,
    Unrecorded,
}

pub fn changes(plaintext: &[u8], ciphertext: &[u8], saved: &lockfile::EntryHashes) -> Changes {
    let plaintext_changed = lockfile::compute_hash(plaintext) != saved.plain_hash;
    let ciphertext_changed = lockfile::compute_hash(ciphertext) != saved.age_hash;
    match (plaintext_changed, ciphertext_changed) {
        (false, false) => Changes::Unchanged,
        (false, true) => Changes::Ciphertext,
        (true, false) => Changes::Plaintext,
        (true, true) => Changes::Both,
    }
}

pub fn presence(plaintext: bool, ciphertext: bool) -> State {
    match (plaintext, ciphertext) {
        (false, false) => State::Missing,
        (true, false) => State::PlaintextOnly,
        (false, true) => State::CiphertextOnly,
        (true, true) => State::Pair(Changes::Unrecorded),
    }
}

pub fn decide_encrypt(snapshot: State, force: bool, reencrypt: bool) -> EncryptDecision {
    match snapshot {
        State::Missing | State::CiphertextOnly => EncryptDecision::MissingPlaintext,
        State::PlaintextOnly | State::Pair(Changes::Plaintext) => EncryptDecision::Encrypt,
        State::Pair(Changes::Unchanged) if reencrypt => EncryptDecision::Encrypt,
        State::Pair(Changes::Both | Changes::Unrecorded) if force => EncryptDecision::Encrypt,
        State::Pair(Changes::Unchanged) => EncryptDecision::Unchanged,
        State::Pair(Changes::Unrecorded) => EncryptDecision::Unrecorded,
        State::Pair(Changes::Both) => EncryptDecision::BothChanged,
        State::Pair(Changes::Ciphertext) => EncryptDecision::CiphertextChanged,
    }
}

pub fn decide_decrypt(snapshot: State, force: bool) -> DecryptDecision {
    match snapshot {
        State::Missing | State::PlaintextOnly => DecryptDecision::MissingCiphertext,
        State::CiphertextOnly | State::Pair(Changes::Ciphertext) => DecryptDecision::Decrypt,
        State::Pair(Changes::Both | Changes::Plaintext | Changes::Unrecorded) if force => {
            DecryptDecision::Decrypt
        }
        State::Pair(Changes::Unchanged) => DecryptDecision::Unchanged,
        State::Pair(Changes::Unrecorded) => DecryptDecision::Unrecorded,
        State::Pair(Changes::Both) => DecryptDecision::BothChanged,
        State::Pair(Changes::Plaintext) => DecryptDecision::PlaintextChanged,
    }
}

#[cfg(test)]
mod tests {
    use crate::core::entry;
    use crate::libs::lockfile;

    #[test]
    fn presence_classifies_every_combination() {
        let cases = [
            (false, false, entry::State::Missing),
            (true, false, entry::State::PlaintextOnly),
            (false, true, entry::State::CiphertextOnly),
            (true, true, entry::State::Pair(entry::Changes::Unrecorded)),
        ];
        for (plaintext, ciphertext, expected) in cases {
            assert_eq!(entry::presence(plaintext, ciphertext), expected);
        }
    }

    #[test]
    fn changes_classifies_every_hash_combination() {
        let saved = lockfile::EntryHashes {
            age_hash: lockfile::compute_hash(b"ciphertext"),
            plain_hash: lockfile::compute_hash(b"plaintext"),
        };
        let cases: [(&[u8], &[u8], entry::Changes); 4] = [
            (b"plaintext", b"ciphertext", entry::Changes::Unchanged),
            (b"new plain", b"ciphertext", entry::Changes::Plaintext),
            (b"plaintext", b"new cipher", entry::Changes::Ciphertext),
            (b"new plain", b"new cipher", entry::Changes::Both),
        ];
        for (plaintext, ciphertext, expected) in cases {
            assert_eq!(entry::changes(plaintext, ciphertext, &saved), expected);
        }
    }

    #[test]
    fn encryption_preserves_exact_decisions_with_force_and_reencryption() {
        let cases = [
            (
                entry::State::Missing,
                entry::EncryptDecision::MissingPlaintext,
            ),
            (
                entry::State::CiphertextOnly,
                entry::EncryptDecision::MissingPlaintext,
            ),
            (entry::State::PlaintextOnly, entry::EncryptDecision::Encrypt),
            (
                entry::State::Pair(entry::Changes::Plaintext),
                entry::EncryptDecision::Encrypt,
            ),
            (
                entry::State::Pair(entry::Changes::Ciphertext),
                entry::EncryptDecision::CiphertextChanged,
            ),
            (
                entry::State::Pair(entry::Changes::Both),
                entry::EncryptDecision::BothChanged,
            ),
            (
                entry::State::Pair(entry::Changes::Unrecorded),
                entry::EncryptDecision::Unrecorded,
            ),
            (
                entry::State::Pair(entry::Changes::Unchanged),
                entry::EncryptDecision::Unchanged,
            ),
        ];
        for (snapshot, unforced) in cases {
            for force in [false, true] {
                for reencrypt in [false, true] {
                    let expected =
                        match snapshot {
                            entry::State::Pair(entry::Changes::Unchanged) if reencrypt => {
                                entry::EncryptDecision::Encrypt
                            }
                            entry::State::Pair(
                                entry::Changes::Both | entry::Changes::Unrecorded,
                            ) if force => entry::EncryptDecision::Encrypt,
                            entry::State::Missing
                            | entry::State::CiphertextOnly
                            | entry::State::PlaintextOnly
                            | entry::State::Pair(_) => unforced,
                        };
                    assert_eq!(entry::decide_encrypt(snapshot, force, reencrypt), expected);
                }
            }
        }
    }

    #[test]
    fn decryption_preserves_exact_decisions_with_force() {
        let cases = [
            (
                entry::State::Missing,
                entry::DecryptDecision::MissingCiphertext,
            ),
            (
                entry::State::PlaintextOnly,
                entry::DecryptDecision::MissingCiphertext,
            ),
            (
                entry::State::CiphertextOnly,
                entry::DecryptDecision::Decrypt,
            ),
            (
                entry::State::Pair(entry::Changes::Ciphertext),
                entry::DecryptDecision::Decrypt,
            ),
            (
                entry::State::Pair(entry::Changes::Plaintext),
                entry::DecryptDecision::PlaintextChanged,
            ),
            (
                entry::State::Pair(entry::Changes::Both),
                entry::DecryptDecision::BothChanged,
            ),
            (
                entry::State::Pair(entry::Changes::Unrecorded),
                entry::DecryptDecision::Unrecorded,
            ),
            (
                entry::State::Pair(entry::Changes::Unchanged),
                entry::DecryptDecision::Unchanged,
            ),
        ];
        for (snapshot, unforced) in cases {
            for force in [false, true] {
                let expected = match snapshot {
                    entry::State::Pair(
                        entry::Changes::Both
                        | entry::Changes::Plaintext
                        | entry::Changes::Unrecorded,
                    ) if force => entry::DecryptDecision::Decrypt,
                    entry::State::Missing
                    | entry::State::CiphertextOnly
                    | entry::State::PlaintextOnly
                    | entry::State::Pair(_) => unforced,
                };
                assert_eq!(entry::decide_decrypt(snapshot, force), expected);
            }
        }
    }
}
