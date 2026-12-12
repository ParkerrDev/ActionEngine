/// A command is safe when every part of a pipeline or list starts with a
/// whitelisted program and nothing writes through a redirect or substitution.
#[must_use]
pub fn read_only(cmd: &str, safe: &[String]) -> bool {
    command_is_safe(cmd, safe)
}

fn command_is_safe(cmd: &str, safe: &[String]) -> bool {
    // Redirects that only merge or drop output write nothing.
    let cmd = &cmd
        .replace("2>&1", "")
        .replace("2>/dev/null", "")
        .replace(">/dev/null", "");
    if cmd.contains('>') || cmd.contains('`') || cmd.contains("$(") || cmd.contains("sudo") {
        return false;
    }
    let risky_git = [
        "push",
        "reset",
        "clean",
        "checkout",
        "rebase",
        "branch -D",
        "commit",
        "stash",
    ];
    cmd.split(['|', ';', '&', '\n'])
        .filter(|p| !p.trim().is_empty())
        .all(|part| {
            let words: Vec<&str> = part
                .split_whitespace()
                .filter(|w| !w.contains('='))
                .collect();
            let Some(first) = words.first() else {
                return true;
            };
            let prog = first.rsplit('/').next().unwrap_or(first);
            if prog == "git" && risky_git.iter().any(|r| part.contains(r)) {
                return false;
            }
            if prog == "find" && (part.contains("-delete") || part.contains("-exec")) {
                return false;
            }
            safe.iter().any(|s| s == prog)
        })
}
