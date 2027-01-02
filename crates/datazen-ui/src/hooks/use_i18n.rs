
use crate::i18n;

pub type I18nParams<'a> = &'a [(&'a str, &'a str)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseI18n {
    pub language: &'static str,
}

impl UseI18n {
    pub fn new() -> Self {
        Self { language: "zh-CN" }
    }

    pub fn t<'k>(&self, key: &'k str) -> &'k str {
        i18n::t(key)
    }

    pub fn t_with_params(&self, key: &str, params: I18nParams<'_>) -> String {
        format_message(i18n::t(key), params)
    }
}

impl Default for UseI18n {
    fn default() -> Self {
        Self::new()
    }
}

pub fn format_message(template: &str, params: I18nParams<'_>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let close = match after.find('}') {
            Some(close) => close,
            None => {
                out.push_str(&rest[open..]);
                return out;
            }
        };
        let name = &after[..close];
        if !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            match params.iter().find(|(k, _)| *k == name) {
                Some((_, value)) => out.push_str(value),
                None => {
                    out.push('{');
                    out.push_str(name);
                    out.push('}');
                }
            }
        } else {
            out.push('{');
            out.push_str(name);
            out.push('}');
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hook_face_is_the_single_table() {
        let hook = UseI18n::new();
        assert_eq!(hook.language, "zh-CN");
        assert_eq!(hook.t("common.save"), "保存");
        assert_eq!(hook.t("common.cancel"), "取消");
        let missing = format!("no.{}.key", "such");
        assert_eq!(hook.t(&missing), missing);
    }

    #[test]
    fn params_interpolate_and_unknown_tokens_stay_verbatim() {
        let hook = UseI18n::new();
        assert_eq!(
            hook.t_with_params("no.such.{name}", &[("name", "value")]),
            "no.such.value"
        );
        assert_eq!(format_message("{a}-{b}", &[("a", "1"), ("b", "2")]), "1-2");
        assert_eq!(format_message("{a} {c}", &[("a", "1")]), "1 {c}");
        assert_eq!(format_message("{a b} {1a}", &[("a b", "x")]), "{a b} {1a}");
        assert_eq!(format_message("{}", &[]), "{}");
        assert_eq!(format_message("a { b", &[]), "a { b");
        assert_eq!(format_message("} a", &[]), "} a");
        assert_eq!(format_message("{a}", &[("a", "{x}")]), "{x}");
    }
}
