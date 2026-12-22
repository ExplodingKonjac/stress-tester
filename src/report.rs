//! Terminal output: banner, progress, per-test lines, failure reports, summary.

use colored::ColoredString;
use colored::Colorize;
use std::io::{IsTerminal, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::judge::{Limits, TestReport, Verdict};

/// Width of the label column in the banner and build lines.
const LABEL_W: usize = 12;
/// Width of the program-name column, shared by the banner and build lines.
const NAME_W: usize = 24;
/// Width of the label column in the failure report.
const KEY_W: usize = 9;
/// Width of the verdict column in per-test lines.
const VERDICT_W: usize = 7;

pub fn verdict_text(v: Verdict) -> &'static str {
    match v {
        Verdict::Ac => "AC",
        Verdict::Wa => "WA",
        Verdict::Tle => "TLE",
        Verdict::Mle => "MLE",
        Verdict::Re => "RE",
        Verdict::Failed => "FAILED",
    }
}

pub fn verdict_badge(v: Verdict) -> ColoredString {
    let s = verdict_text(v);
    match v {
        Verdict::Ac => s.green().bold(),
        Verdict::Wa | Verdict::Re | Verdict::Failed => s.red().bold(),
        Verdict::Tle => s.yellow().bold(),
        Verdict::Mle => s.magenta().bold(),
    }
}

pub fn fmt_duration(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s < 1.0 {
        format!("{} ms", d.as_millis())
    } else {
        format!("{s:.2} s")
    }
}

/// A `label  value` row with the label padded to a fixed column.
fn row(label: &str, value: &str) -> String {
    format!("  {label:<LABEL_W$}{value}")
}

pub struct Banner<'a> {
    pub candidate: &'a str,
    pub candidate_lang: &'a str,
    pub reference: &'a str,
    pub reference_lang: &'a str,
    pub generator: &'a str,
    pub generator_lang: &'a str,
    pub checker: &'a str,
    pub limits: Limits,
    pub jobs: usize,
    pub start_seed: u64,
    pub max_tests: Option<u64>,
}

pub fn print_banner(b: &Banner) {
    println!("{}", "Test Information".bold());
    println!(
        "{}",
        row(
            "candidate",
            &format!("{:<NAME_W$}({})", b.candidate, b.candidate_lang)
        )
    );
    println!(
        "{}",
        row(
            "reference",
            &format!("{:<NAME_W$}({})", b.reference, b.reference_lang)
        )
    );
    println!(
        "{}",
        row(
            "generator",
            &format!("{:<NAME_W$}({})", b.generator, b.generator_lang)
        )
    );
    println!("{}", row("checker", b.checker));
    println!(
        "{}",
        row(
            "limits",
            &format!(
                "TL {} / ML {}",
                format_secs(b.limits.cpu_time),
                crate::judge::format_memory(b.limits.memory),
            )
        )
    );
    println!(
        "{}",
        row(
            "metadata",
            &format!(
                "{} jobs, {} tests, seed {}",
                b.jobs,
                match b.max_tests {
                    Some(n) => n.to_string(),
                    None => "∞".to_owned(),
                },
                b.start_seed,
            )
        )
    );
    println!();
}

fn format_secs(d: Duration) -> String {
    format!("{}s", d.as_secs_f64())
}

/// One line per finished test, e.g. `  #42    AC      3 ms    2.1 MB`.
pub fn print_test_line(report: &TestReport) {
    let text = verdict_text(report.verdict);
    let pad = VERDICT_W.saturating_sub(text.len());
    let badge = format!("{}{}", verdict_badge(report.verdict), " ".repeat(pad));
    println!(
        "  #{:<6} {} {:>8}  {:>9}",
        report.seed,
        badge,
        fmt_duration(report.candidate_time),
        crate::judge::format_memory(report.candidate_memory),
    );
}

/// Live counter redrawn in place on the current terminal line.
pub struct Progress {
    enabled: bool,
    start: Instant,
    passed: u64,
}

impl Progress {
    /// `enabled` is false when the counter should not be drawn at all
    /// (non-TTY output, or `--verbose`, where per-test lines are printed).
    pub fn new(start: Instant, enabled: bool) -> Self {
        Progress {
            enabled,
            start,
            passed: 0,
        }
    }

    pub fn record(&mut self, report: &TestReport) {
        if report.verdict == Verdict::Ac {
            self.passed += 1;
        }
        self.draw();
    }

    /// Erase the counter line, leaving the cursor on it.
    pub fn clear(&mut self) {
        if !self.enabled {
            return;
        }
        print!("\r\x1b[2K");
        let _ = std::io::stdout().flush();
    }

    fn draw(&self) {
        if !self.enabled {
            return;
        }
        let elapsed = self.start.elapsed().as_secs_f64();
        let rate = if elapsed > 0.0 {
            self.passed as f64 / elapsed
        } else {
            0.0
        };
        print!(
            "\r\x1b[2K  {} passed  {:.1}s  {:.1} tests/s",
            self.passed, elapsed, rate
        );
        let _ = std::io::stdout().flush();
    }
}

/// Whether stdout is an interactive terminal.
pub fn stdout_is_terminal() -> bool {
    std::io::stdout().is_terminal()
}

pub fn print_failure(report: &TestReport, limits: &Limits, artifact_dir: Option<&Path>) {
    println!();
    let title = match report.failed_aux {
        Some(p) => format!("{} ({})", verdict_badge(report.verdict), p.name()),
        None => format!("{}", verdict_badge(report.verdict)),
    };
    println!("{} on test #{}", title, report.seed);
    println!(
        "  {:<KEY_W$}{}  (limit {})",
        "cpu",
        fmt_duration(report.candidate_time),
        format_secs(limits.cpu_time),
    );
    println!(
        "  {:<KEY_W$}{}",
        "wall",
        fmt_duration(report.candidate_wall_time),
    );
    println!(
        "  {:<KEY_W$}{}  (limit {})",
        "memory",
        crate::judge::format_memory(report.candidate_memory),
        crate::judge::format_memory(limits.memory),
    );
    if !report.message.is_empty() {
        println!("  {:<KEY_W$}{}", "reason", report.message);
    }
    if report.verdict == Verdict::Wa
        && let Some(diff) = render_diff(&report.reference_output, &report.candidate_output)
    {
        println!(
            "  diff ({} expected, {} found):",
            "-".green(),
            "+".red()
        );
        for line in diff {
            println!("{line}");
        }
    }
    if let Some(dir) = artifact_dir {
        println!("  {:<KEY_W$}{}", "saved", dir.display());
    }
}

const MAX_DIFF_LINES: usize = 30;

/// Colored unified-ish diff between reference (expected) and candidate output.
pub fn render_diff(expected: &Path, found: &Path) -> Option<Vec<String>> {
    let read = |p: &Path| -> Option<String> {
        let meta = std::fs::metadata(p).ok()?;
        if meta.len() > 1_000_000 {
            return None;
        }
        std::fs::read(p)
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    let a = read(expected)?;
    let b = read(found)?;
    if a == b {
        return None;
    }

    use similar::{ChangeTag, TextDiff};
    let diff = TextDiff::from_lines(&a, &b);
    let mut out = Vec::new();
    for change in diff.iter_all_changes() {
        if out.len() >= MAX_DIFF_LINES {
            out.push(format!("    {} more lines...", "...".dimmed()));
            break;
        }
        // Trim before coloring: `ColoredString` derefs to the *uncolored*
        // input, so trimming after `.green()`/`.red()` would drop the color.
        let text = format!("{change}").trim_end_matches('\n').to_owned();
        let (prefix, colored) = match change.tag() {
            ChangeTag::Equal => (' ', text.normal()),
            ChangeTag::Delete => ('-', text.green()),
            ChangeTag::Insert => ('+', text.red()),
        };
        out.push(format!("    {prefix} {colored}"));
    }
    Some(out)
}

pub fn print_summary(passed: u64, elapsed: Duration, interrupted: bool) {
    println!();
    let secs = elapsed.as_secs_f64();
    let rate = if secs > 0.0 {
        passed as f64 / secs
    } else {
        0.0
    };
    if interrupted {
        println!(
            "{}  interrupted after {passed} tests, all passed so far ({secs:.1}s)",
            "STOP".yellow().bold()
        );
    } else {
        println!(
            "{}  {passed} tests passed in {secs:.1}s ({rate:.1} tests/s)",
            "OK".green().bold()
        );
    }
}
