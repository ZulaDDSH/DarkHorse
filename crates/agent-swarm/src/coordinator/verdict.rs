/// Appended to the verifier's system prompt.
pub(super) const INSTRUCTION: &str =
    "\nEnd your reply with a final line `VERDICT: PASS` or `VERDICT: FAIL`.";

/// Reads the closing verdict line. A reply without one passes.
pub(super) fn passed(reply: &str) -> bool {
    let Some(last) = reply
        .lines()
        .rev()
        .find(|line| line.chars().any(char::is_alphanumeric))
    else {
        return true;
    };
    let line = last
        .trim_matches(|c: char| !c.is_ascii_alphanumeric())
        .to_ascii_uppercase();
    line.strip_prefix("VERDICT").is_none_or(|rest| {
        !rest
            .trim_start_matches(|c: char| !c.is_ascii_alphanumeric())
            .starts_with("FAIL")
    })
}

#[cfg(test)]
mod tests {
    use super::passed;

    #[test]
    fn only_a_closing_fail_verdict_fails() {
        assert!(!passed("Checked.\nVERDICT: FAIL"));
        assert!(!passed("**Verdict:** fail\n```\n"));
        assert!(!passed("`VERDICT: FAIL` "));
        assert!(passed("VERDICT: PASS"));
        assert!(passed(
            "VERDICT: FAIL was the earlier result\nVERDICT: PASS"
        ));
        assert!(passed("No verdict line here, though one test may fail."));
        assert!(passed(""));
    }
}
