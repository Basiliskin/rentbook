/// A save-time format check, not proof the address exists: one `@`, no whitespace, and a dot
/// inside the domain.
pub fn is_plausible_email(address: &str) -> bool {
    if address.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_part_at_a_dotted_domain_is_plausible() {
        assert!(is_plausible_email("pat@example.test"));
        assert!(!is_plausible_email("not-an-email"));
        assert!(!is_plausible_email("pat@example"));
    }
}
