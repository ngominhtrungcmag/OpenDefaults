use std::borrow::Cow;

/// Replace a home directory prefix while preserving the path's remaining separators.
pub fn redact_home_path(path: &str, home_dir: Option<&str>) -> String {
    redact(path, home_dir, false)
}

pub(crate) fn redact_diagnostic(text: &str, home_dir: Option<&str>) -> String {
    redact(text, home_dir, true)
}

fn redact(value: &str, home_dir: Option<&str>, all_occurrences: bool) -> String {
    let Some(home) = home_dir.filter(|home| !home.is_empty()) else {
        return value.to_owned();
    };
    let windows =
        home.as_bytes().get(1) == Some(&b':') || home.starts_with('\\') || home.starts_with("//");
    let normalized_value = normalize(value, windows);
    let normalized_home = normalize(home, windows);
    let home_prefix = normalized_home.trim_end_matches('/');
    if home_prefix.is_empty() {
        return match normalized_value.as_ref() {
            "/" => "~".into(),
            path if path.starts_with('/') => format!("~{value}"),
            _ => value.to_owned(),
        };
    }
    let mut result = String::new();
    let mut copied = 0;
    for (start, _) in normalized_value.match_indices(home_prefix) {
        let end = start + home_prefix.len();
        let before = normalized_value[..start].chars().next_back();
        let after = normalized_value[end..].chars().next();
        let at_path_start =
            before.is_none() || (all_occurrences && before.is_some_and(is_diagnostic_delimiter));
        let at_component_end = after.is_none()
            || after == Some('/')
            || (all_occurrences && after.is_some_and(is_diagnostic_delimiter));
        if at_path_start && at_component_end {
            result.push_str(&value[copied..start]);
            result.push('~');
            copied = end;
        }
        if !all_occurrences {
            break;
        }
    }
    result.push_str(&value[copied..]);
    result
}

fn normalize(value: &str, windows: bool) -> Cow<'_, str> {
    if windows {
        Cow::Owned(value.replace('\\', "/").to_ascii_lowercase())
    } else {
        Cow::Borrowed(value)
    }
}

fn is_diagnostic_delimiter(value: char) -> bool {
    value.is_whitespace()
        || matches!(
            value,
            '"' | '\'' | '(' | ')' | '[' | ']' | '=' | ':' | ',' | ';'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_home_at_a_component_boundary() {
        for (path, home, expected) in [
            ("/Users/alice", Some("/Users/alice"), "~"),
            ("/Users/alice/Apps", Some("/Users/alice/"), "~/Apps"),
            (
                "/Users/alice2/Apps",
                Some("/Users/alice"),
                "/Users/alice2/Apps",
            ),
            (
                "/Users/Alice/Apps",
                Some("/Users/alice"),
                "/Users/Alice/Apps",
            ),
            ("C:\\Users\\Alice\\Apps", Some("c:/users/alice"), "~\\Apps"),
            ("C:/Users/Alice/Apps", Some("C:\\Users\\Alice\\"), "~/Apps"),
            (
                "\\\\server\\Share\\Alice\\Apps",
                Some("//Server/Share/Alice"),
                "~\\Apps",
            ),
            ("/", Some("/"), "~"),
            ("/Apps", Some("/"), "~/Apps"),
            ("C:\\Apps", Some("C:\\"), "~\\Apps"),
            ("/Apps", None, "/Apps"),
            ("/Apps", Some(""), "/Apps"),
        ] {
            assert_eq!(redact_home_path(path, home), expected);
        }
    }
}
