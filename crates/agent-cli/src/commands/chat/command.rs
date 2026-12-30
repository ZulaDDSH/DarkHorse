/// One line typed into chat: a slash command or a prompt for the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChatCommand {
    Exit,
    Threads,
    Resume(String),
    Status,
    Help,
    Prompt(String),
}

/// Returns `None` for a blank line. Unknown `/words` stay prompts, as before.
pub(crate) fn parse_command(line: &str) -> Option<ChatCommand> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let command = match trimmed {
        "/exit" | "/quit" => ChatCommand::Exit,
        "/threads" => ChatCommand::Threads,
        "/status" => ChatCommand::Status,
        "/help" => ChatCommand::Help,
        "/resume" => ChatCommand::Resume(String::new()),
        other => match other.strip_prefix("/resume ") {
            Some(id) => ChatCommand::Resume(id.trim().to_owned()),
            None => ChatCommand::Prompt(other.to_owned()),
        },
    };
    Some(command)
}

pub(crate) fn help_lines() -> Vec<String> {
    vec![
        "/threads        list recent threads".to_owned(),
        "/resume <id>    switch to another thread".to_owned(),
        "/status         show thread, model and workspace".to_owned(),
        "/help           show this list".to_owned(),
        "/exit           leave chat (/quit also works)".to_owned(),
    ]
}

#[cfg(test)]
mod tests {
    use super::{ChatCommand, parse_command};

    #[test]
    fn blank_lines_are_ignored() {
        assert_eq!(parse_command(""), None);
        assert_eq!(parse_command("   \t "), None);
    }

    #[test]
    fn exit_and_quit_both_leave() {
        assert_eq!(parse_command("/exit"), Some(ChatCommand::Exit));
        assert_eq!(parse_command("  /quit  "), Some(ChatCommand::Exit));
    }

    #[test]
    fn plain_words_are_prompts() {
        assert_eq!(
            parse_command("  fix the bug "),
            Some(ChatCommand::Prompt("fix the bug".to_owned()))
        );
    }

    #[test]
    fn unknown_slash_words_stay_prompts() {
        assert_eq!(
            parse_command("/unknown arg"),
            Some(ChatCommand::Prompt("/unknown arg".to_owned()))
        );
    }

    #[test]
    fn resume_takes_a_trimmed_id() {
        assert_eq!(
            parse_command("/resume   thread-9  "),
            Some(ChatCommand::Resume("thread-9".to_owned()))
        );
        assert_eq!(
            parse_command("/resume"),
            Some(ChatCommand::Resume(String::new()))
        );
    }

    #[test]
    fn status_threads_and_help_parse() {
        assert_eq!(parse_command("/status"), Some(ChatCommand::Status));
        assert_eq!(parse_command("/threads"), Some(ChatCommand::Threads));
        assert_eq!(parse_command("/help"), Some(ChatCommand::Help));
    }
}
