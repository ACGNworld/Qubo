use std::collections::HashSet;

use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTask {
    pub line_number: usize,
    pub task_hash: String,
    pub content: String,
    pub is_done: bool,
}

fn compute_task_hash(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.trim().as_bytes());
    let full = hex::encode(hasher.finalize());
    full[..16].to_string()
}

fn fence_marker(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    if count >= 3 {
        Some((first, count))
    } else {
        None
    }
}

/// Match a markdown task line like `  - [ ] buy milk` or `* [x] done`.
/// Returns `(prefix_end_byte_idx_of_checkbox, is_done, content_str)`.
fn parse_task_line(line: &str) -> Option<(usize, bool, &str)> {
    let trimmed_start = line.trim_start_matches([' ', '\t']);
    let indent_len = line.len() - trimmed_start.len();

    let after_bullet = trimmed_start
        .strip_prefix("- ")
        .or_else(|| trimmed_start.strip_prefix("* "))
        .or_else(|| trimmed_start.strip_prefix("+ "))?;

    let checkbox_start = indent_len + 2;
    if after_bullet.starts_with("[ ] ") || after_bullet == "[ ]" {
        let content = after_bullet.get(4..).unwrap_or("").trim();
        if content.is_empty() {
            return None;
        }
        Some((checkbox_start, false, content))
    } else if after_bullet.starts_with("[x] ")
        || after_bullet.starts_with("[X] ")
        || after_bullet == "[x]"
        || after_bullet == "[X]"
    {
        let content = after_bullet.get(4..).unwrap_or("").trim();
        if content.is_empty() {
            return None;
        }
        Some((checkbox_start, true, content))
    } else {
        None
    }
}

pub fn parse_tasks(md: &str) -> Vec<ParsedTask> {
    let mut tasks = Vec::new();
    let mut active_fence: Option<(char, usize)> = None;

    for (idx, raw_line) in md.lines().enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim_start();

        if let Some((ch, len)) = active_fence {
            if let Some((c2, l2)) = fence_marker(trimmed) {
                if c2 == ch && l2 >= len && trimmed[l2..].trim().is_empty() {
                    active_fence = None;
                }
            }
            continue;
        } else if let Some(marker) = fence_marker(trimmed) {
            active_fence = Some(marker);
            continue;
        }

        if let Some((_, is_done, content)) = parse_task_line(line) {
            tasks.push(ParsedTask {
                line_number: idx + 1,
                task_hash: compute_task_hash(content),
                content: content.to_string(),
                is_done,
            });
        }
    }

    tasks
}

pub fn toggle_task_in_markdown(
    md: &str,
    line_number: usize,
    task_hash: &str,
    is_done: bool,
) -> Option<String> {
    let tasks = parse_tasks(md);
    let target = tasks
        .iter()
        .find(|t| t.line_number == line_number && t.task_hash == task_hash)
        .or_else(|| tasks.iter().find(|t| t.task_hash == task_hash))?;

    let target_line_idx = target.line_number - 1;
    let line_ending = if md.contains("\r\n") { "\r\n" } else { "\n" };
    let had_trailing_newline = md.ends_with('\n');

    let mut lines: Vec<String> = md
        .lines()
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();

    let line = lines.get_mut(target_line_idx)?;
    let (checkbox_start, _, _) = parse_task_line(line)?;
    let replacement = if is_done { "[x]" } else { "[ ]" };
    line.replace_range(checkbox_start..checkbox_start + 3, replacement);

    let mut out = lines.join(line_ending);
    if had_trailing_newline {
        out.push_str(line_ending);
    }
    Some(out)
}

/// Extract `[[Note Title]]` and `[[todo:Todo Title]]` references outside fenced/inline code.
pub fn extract_wiki_links(md: &str) -> (Vec<String>, Vec<String>) {
    let mut note_titles = Vec::new();
    let mut todo_titles = Vec::new();
    let mut active_fence: Option<(char, usize)> = None;

    for raw_line in md.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim_start();

        if let Some((ch, len)) = active_fence {
            if let Some((c2, l2)) = fence_marker(trimmed) {
                if c2 == ch && l2 >= len && trimmed[l2..].trim().is_empty() {
                    active_fence = None;
                }
            }
            continue;
        } else if let Some(marker) = fence_marker(trimmed) {
            active_fence = Some(marker);
            continue;
        }

        let mut rest = line;
        // Strip simple inline code spans and scan [[...]]
        while let Some(start) = rest.find("[[") {
            let before = &rest[..start];
            if before.matches('`').count() % 2 == 1 {
                rest = &rest[start + 2..];
                continue;
            }
            let after_open = &rest[start + 2..];
            if let Some(end) = after_open.find("]]") {
                let inner = after_open[..end].trim();
                if !inner.is_empty() {
                    if let Some(todo_ref) = inner
                        .strip_prefix("todo:")
                        .or_else(|| inner.strip_prefix("TODO:"))
                    {
                        let t = todo_ref.trim();
                        if !t.is_empty() && !todo_titles.iter().any(|x| x == t) {
                            todo_titles.push(t.to_string());
                        }
                    } else if !note_titles.iter().any(|x| x == inner) {
                        note_titles.push(inner.to_string());
                    }
                }
                rest = &after_open[end + 2..];
            } else {
                break;
            }
        }
    }

    (note_titles, todo_titles)
}

pub fn extract_attachment_ids(md: &str) -> HashSet<String> {
    extract_prefixed_ids(md, "/api/v1/attachments/")
}

pub fn extract_drive_file_ids(md: &str) -> HashSet<String> {
    extract_prefixed_ids(md, "/api/v1/drive/files/")
}

fn extract_prefixed_ids(md: &str, prefix: &str) -> HashSet<String> {
    let mut ids = HashSet::new();
    let mut rest = md;

    while let Some(pos) = rest.find(prefix) {
        let after = &rest[pos + prefix.len()..];
        let id: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        if !id.is_empty() {
            ids.insert(id);
        }
        rest = after;
    }

    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_toggles_tasks_ignoring_code_blocks() {
        let md = "# Title\n\n- [ ] First task\n```md\n- [ ] Not a real task\n```\n  * [x] Second task\n";
        let tasks = parse_tasks(md);
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].line_number, 3);
        assert_eq!(tasks[0].content, "First task");
        assert!(!tasks[0].is_done);
        assert_eq!(tasks[1].line_number, 7);
        assert!(tasks[1].is_done);

        let toggled = toggle_task_in_markdown(md, 3, &tasks[0].task_hash, true).unwrap();
        assert!(toggled.contains("- [x] First task"));
        assert!(toggled.contains("```md\n- [ ] Not a real task\n```"));
    }

    #[test]
    fn extracts_wiki_links_and_attachments() {
        let md = "See [[Design Doc]] and [[todo:Ship MVP]]!\n![img](/api/v1/attachments/abc-123)";
        let (notes, todos) = extract_wiki_links(md);
        assert_eq!(notes, vec!["Design Doc"]);
        assert_eq!(todos, vec!["Ship MVP"]);
        let atts = extract_attachment_ids(md);
        assert!(atts.contains("abc-123"));
    }
}
