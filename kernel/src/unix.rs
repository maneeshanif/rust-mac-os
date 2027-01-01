//! Classic Unix text filters used by the shell's pipes.
use alloc::{format, string::{String, ToString}, vec::Vec};

pub fn is_filter(cmd: &str) -> bool { matches!(cmd, "grep" | "wc" | "head" | "tail" | "sort" | "uniq") }

/// Runs one filter over `input`. `args` holds its options (and the pattern for grep).
pub fn filter(cmd: &str, args: &[&str], input: &str) -> Result<String, &'static str> {
    let has = |f: &str| args.contains(&f);
    let lines: Vec<&str> = input.lines().collect();
    let count = || args.iter().rev().find_map(|a| a.trim_start_matches('-').parse::<usize>().ok()).unwrap_or(10);
    let join = |v: &[&str]| v.iter().map(|l| format!("{l}\n")).collect::<String>();
    Ok(match cmd {
        "grep" => {
            let pattern = args.iter().find(|a| !a.starts_with('-')).ok_or("usage: grep [-i] [-v] [-c] <text>")?;
            let fold = |s: &str| if has("-i") { s.to_lowercase() } else { s.to_string() };
            let hits: Vec<&str> = lines.iter().copied().filter(|l| fold(l).contains(&fold(pattern)) != has("-v")).collect();
            if has("-c") { format!("{}\n", hits.len()) } else { join(&hits) }
        }
        "wc" => {
            let (l, w, c) = (lines.len(), input.split_whitespace().count(), input.len());
            if has("-l") { format!("{l}\n") } else if has("-w") { format!("{w}\n") } else if has("-c") { format!("{c}\n") }
            else { format!("{l} {w} {c}\n") }
        }
        "head" => join(&lines[..count().min(lines.len())]),
        "tail" => join(&lines[lines.len() - count().min(lines.len())..]),
        "sort" => {
            let mut v = lines;
            v.sort_unstable();
            if has("-r") { v.reverse(); }
            join(&v)
        }
        "uniq" => { let mut v = lines; v.dedup(); join(&v) }
        _ => return Err("unknown filter"),
    })
}

/// One-line manual entries.
pub fn man(topic: &str) -> Option<&'static str> {
    Some(match topic {
        "ls" => "ls [dir]: list a folder",
        "cat" => "cat <file>: print a file",
        "echo" => "echo <text>: print text. Use > to save it, >> to append",
        "cp" => "cp <from> <to>: copy a file",
        "mv" => "mv <from> <to>: rename or move a file",
        "touch" => "touch <file>: create an empty file",
        "rm" => "rm <file>: delete a file",
        "grep" => "grep [-i -v -c] <text> [file]: keep matching lines",
        "wc" => "wc [-l -w -c] [file]: count lines, words, characters",
        "head" => "head [-n] [file]: first lines (10 by default)",
        "tail" => "tail [-n] [file]: last lines (10 by default)",
        "sort" => "sort [-r] [file]: order lines",
        "uniq" => "uniq [file]: drop repeated neighbouring lines",
        "ps" => "ps: list processes",
        "kill" => "kill <pid>: stop a user process",
        "useradd" => "useradd <name> [admin]: add an account (administrators only)",
        "passwd" => "passwd: change your password",
        "lock" => "lock: lock the screen. logout: end the session",
        "log" => "log: the audit log (administrators only)",
        "trash" => "trash, restore <name>, emptytrash. rm -f deletes for good",
        "pipe" | "|" => "a | b: send the output of a into b. Example: ls | grep txt | wc -l",
        _ => return None,
    })
}
