//! What the fixture process and the tests agree on.

/// Size of the buffer that the fixture exposes.
pub const BUFFER_LEN: usize = 64 * 1024;

/// Initial contents of the buffer. The sequence repeats only after 251 bytes,
/// so data read from a wrong offset does not match.
pub fn initial_contents() -> Vec<u8> {
    (0..BUFFER_LEN).map(|index| (index % 251) as u8).collect()
}
