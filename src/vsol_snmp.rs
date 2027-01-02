#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_vsol_pon_and_onu_indexes() {
        assert!(validate_indexes(1, 1));
        assert!(validate_indexes(8, 128));
        assert!(!validate_indexes(0, 1));
        assert!(!validate_indexes(9, 1));
        assert!(!validate_indexes(1, 0));
        assert!(!validate_indexes(1, 129));
    }

    #[test]
    fn appends_two_table_indexes_to_the_base_oid() {
        assert_eq!(
            indexed_oid(&[1, 3, 6, 1, 4], 4, 10),
            vec![1, 3, 6, 1, 4, 4, 10]
        );
    }

    #[test]
    fn maps_documented_vsol_phase_status_values() {
        assert_eq!(phase_status_label(0), "Logging");
        assert_eq!(phase_status_label(1), "LOS");
        assert_eq!(phase_status_label(2), "Sync MIB");
        assert_eq!(phase_status_label(3), "Working");
        assert_eq!(phase_status_label(4), "Dying Gasp");
        assert_eq!(phase_status_label(5), "Authentication Failed");
        assert_eq!(phase_status_label(6), "Offline");
        assert_eq!(phase_status_label(99), "Unknown");
    }

    #[test]
    fn parses_signed_decimal_optical_values() {
        assert_eq!(parse_optical_value(b"-21.08"), Some(-21.08));
        assert_eq!(parse_optical_value(b"-7"), Some(-7.0));
    }

    #[test]
    fn rejects_invalid_optical_values() {
        assert_eq!(parse_optical_value(b"not-a-number"), None);
        assert_eq!(parse_optical_value(b"NaN"), None);
        assert_eq!(parse_optical_value(b"inf"), None);
        assert_eq!(parse_optical_value(b""), None);
    }
}
