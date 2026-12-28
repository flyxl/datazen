use std::fmt;

pub enum ErrorLike<'a> {
    Error { message: &'a str },
    Value(&'a dyn fmt::Display),
}

impl fmt::Display for ErrorLike<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Error { message } => formatter.write_str(message),
            Self::Value(value) => fmt::Display::fmt(*value, formatter),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_values_use_their_message_verbatim() {
        assert_eq!(
            ErrorLike::Error {
                message: "connection failed"
            }
            .to_string(),
            "connection failed"
        );
        assert_eq!(ErrorLike::Error { message: "" }.to_string(), "");
        assert_eq!(
            ErrorLike::Error {
                message: "  spaced  "
            }
            .to_string(),
            "  spaced  "
        );
        assert_eq!(
            ErrorLike::Error {
                message: "line one\nline two"
            }
            .to_string(),
            "line one\nline two"
        );
    }

    #[test]
    fn non_error_values_use_their_display_form() {
        let number = 42;
        let flag = false;
        let text = "plain";
        let symbol = 'x';
        assert_eq!(ErrorLike::Value(&number).to_string(), "42");
        assert_eq!(ErrorLike::Value(&flag).to_string(), "false");
        assert_eq!(ErrorLike::Value(&text).to_string(), "plain");
        assert_eq!(ErrorLike::Value(&symbol).to_string(), "x");
    }
}
