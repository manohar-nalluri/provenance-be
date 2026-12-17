//! The Spec ID format, shared by the Spec endpoints and ADR validation.

/// Longest Spec ID accepted, in characters.
pub const MAX_SPEC_ID_LEN: usize = 200;

/// Whether `spec_id` is a well-formed Spec ID: 1-200 characters shaped
/// `<8 lowercase hex>_Spec_<3+ digits>_<kebab-case functional name>`,
/// e.g. `3fa9c2d1_Spec_004_tax-rounding`.
pub fn is_valid_spec_id(spec_id: &str) -> bool {
    if spec_id.len() > MAX_SPEC_ID_LEN {
        return false;
    }
    let Some((author, rest)) = spec_id.split_once("_Spec_") else {
        return false;
    };
    let Some((number, name)) = rest.split_once('_') else {
        return false;
    };
    is_author(author) && is_number(number) && is_kebab_case(name)
}

fn is_author(s: &str) -> bool {
    s.len() == 8 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_number(s: &str) -> bool {
    s.len() >= 3 && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_kebab_case(s: &str) -> bool {
    s.split('-').all(|word| {
        !word.is_empty()
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}
