const SAFE_DIAGNOSTIC_SEPARATOR: &str = "\n\n[DataZen safe diagnostic]\n";

pub(super) fn split_safe_diagnostic(error: &str) -> (&str, Option<&str>) {
    let Some((classification, diagnostic)) = error.split_once(SAFE_DIAGNOSTIC_SEPARATOR) else {
        return (error, None);
    };
    let diagnostic = diagnostic.trim();
    if diagnostic.is_empty() {
        (classification, None)
    } else {
        (classification, Some(diagnostic))
    }
}

pub(super) fn detail_for_display(error: &str) -> &str {
    split_safe_diagnostic(error).1.unwrap_or(error)
}

pub(super) fn is_sql_error(error: &str) -> bool {
    split_safe_diagnostic(error).0 == "the statement failed: SqlError"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_only_the_host_safe_diagnostic_suffix() {
        assert_eq!(
            split_safe_diagnostic(
                "the statement failed: SqlError\n\n[DataZen safe diagnostic]\nrelation missing"
            ),
            ("the statement failed: SqlError", Some("relation missing"))
        );
        assert_eq!(
            split_safe_diagnostic("the statement failed: SqlError"),
            ("the statement failed: SqlError", None)
        );
        assert!(is_sql_error(
            "the statement failed: SqlError\n\n[DataZen safe diagnostic]\nrelation missing"
        ));
        assert!(!is_sql_error(
            "the statement failed: SqlError from transport"
        ));
    }

    #[test]
    fn aborted_transaction_detail_uses_the_same_safe_message_as_react() {
        let error = "the statement failed: SqlError\n\n[DataZen safe diagnostic]\nfailed: driver error: division by zero";
        assert_eq!(
            detail_for_display(error),
            "failed: driver error: division by zero"
        );
        assert_eq!(detail_for_display("division by zero"), "division by zero");
    }
}
