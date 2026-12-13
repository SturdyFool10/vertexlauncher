#[derive(Default)]
pub(super) struct MessageVisitor {
    pub(super) message: String,
    pub(super) fields: String,
    /// Where the event came from when it was not logged by Rust code of ours: the engine's C++ call site (file relative to its
    /// project, forwarded by `vertex_shell::logging` as the `origin_file` and `origin_line` fields). Empty when there is none.
    origin_file: String,
    origin_line: u64,
}

impl MessageVisitor {
    /// The location to show for the event: the origin the event names for itself (`file:line`) when it has one, otherwise the
    /// Rust module path of the call site, as [`format_module_path`](super::format_module_path) spells it.
    pub(super) fn location(&self, target: &str, file: Option<&str>) -> String {
        if self.origin_file.is_empty() {
            return super::format_module_path(target, file);
        }
        if self.origin_line == 0 {
            self.origin_file.clone()
        } else {
            format!("{}:{}", self.origin_file, self.origin_line)
        }
    }
}

impl tracing::field::Visit for MessageVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let rendered = format!("{value:?}");
        match field.name() {
            "origin_file" => {
                self.origin_file = rendered.trim_matches('"').replace('\\', "/");
                return;
            }
            "origin_line" => {
                self.origin_line = rendered.parse().unwrap_or(0);
                return;
            }
            // Wordy and already part of the location's story; the log keeps the message and where it came from.
            "origin_function" => return,
            _ => {}
        }
        let sanitized = sanitize_field_value(field.name(), &rendered);
        if field.name() == "message" {
            self.message = sanitized.trim_matches('"').to_owned();
            return;
        }
        if !self.fields.is_empty() {
            self.fields.push(' ');
        }
        self.fields.push_str(field.name());
        self.fields.push('=');
        self.fields.push_str(sanitized.trim_matches('"'));
    }
}

fn sanitize_field_value(field_name: &str, rendered: &str) -> String {
    let normalized = field_name.to_ascii_lowercase();
    let sanitized_rendered = launcher_ui::privacy::sanitize_text_for_log(rendered);
    let sensitive = [
        "token",
        "secret",
        "password",
        "cookie",
        "authorization",
        "verifier",
        "code",
        "session",
        "display_name",
        "player_name",
        "player_uuid",
        "xuid",
        "account_key",
        "profile_id",
    ];
    if sensitive.iter().any(|needle| normalized.contains(needle)) {
        "\"[redacted]\"".to_owned()
    } else {
        sanitized_rendered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_with_an_origin_shows_it_instead_of_the_call_site() {
        let mut visitor = MessageVisitor::default();
        assert_eq!(visitor.location("vertex_shell::logging", Some("crates/vertex_shell/src/logging.rs")), "vertex_shell/logging.rs");
        visitor.origin_file = "Engine/src/Engine/EngineImpl.cpp".to_owned();
        visitor.origin_line = 1359;
        assert_eq!(visitor.location("sturdy", Some("crates/vertex_shell/src/logging.rs")), "Engine/src/Engine/EngineImpl.cpp:1359");
        visitor.origin_line = 0;
        assert_eq!(visitor.location("sturdy", None), "Engine/src/Engine/EngineImpl.cpp");
    }
}
