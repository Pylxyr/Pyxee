//! Asks `YouTube`'s `player` endpoint as every client Pyxee knows (`pyxee_sources::innertube::CLIENTS`) and writes a
//! report of which of them hand out a stream that really plays. `YouTube` changes which clients it serves without notice,
//! so this is how the table is kept honest: run it, read the verdicts, and send the report back.
//!
//!   probeclients [--id <video id>]... [--only KEY,KEY] [--out probe-report.md] [--pause SECONDS] [--no-visitor]
//!
//! Requests are made as a visitor (the id `YouTube` hands every browser) unless `--no-visitor` is given; running both
//! shows what the visitor id changes.
//!
//! Per client and video it makes one request for the answer and two small ranged reads (the first byte and one from
//! the middle) of the stream it picked. Stream addresses are never printed or written, and neither is any IP address.
//! Exit code 1 if no client passes.

use anyhow::{Context, Result, bail};
use pyxee_sources::innertube::{
    CLIENTS, Client, Diagnosis, Verdict, diagnose, use_visitor_data, visitor_data,
};
use std::fmt::Write as _;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Two widely available songs: an official video and a "Topic" track.
const DEFAULT_IDS: [&str; 3] = ["dQw4w9WgXcQ", "zFYEYRcjK2g", "kJQP7kiw5Fk"];

struct Args {
    ids: Vec<String>,
    only: Option<Vec<String>>,
    out: String,
    pause: Duration,
    visitor: bool,
}

fn parse_args() -> Result<Args> {
    let mut a = Args {
        ids: Vec::new(),
        only: None,
        out: "probe-report.md".into(),
        pause: Duration::from_secs(1),
        visitor: true,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--id" => a.ids.push(value()?),
            "--only" => {
                a.only = Some(
                    value()?
                        .split(',')
                        .map(|k| k.trim().to_ascii_uppercase())
                        .collect(),
                );
            }
            "--out" => a.out = value()?,
            "--no-visitor" => a.visitor = false,
            "--pause" => {
                a.pause = Duration::from_secs_f64(
                    value()?.parse().context("--pause is a number of seconds")?,
                );
            }
            other => bail!("unknown option {other}; see the top of probeclients.rs"),
        }
    }
    if a.ids.is_empty() {
        a.ids = DEFAULT_IDS.map(String::from).to_vec();
    }
    if let Some(bad) = a.ids.iter().find(|i| {
        i.len() != 11
            || !i
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }) {
        bail!("{bad:?} is not a YouTube video id (11 characters)");
    }
    Ok(a)
}

/// `2026-12-03 09:30 UTC`, from the system clock (days since 1970 to a civil date, after Howard Hinnant).
fn now_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60
    )
}

fn word(v: Verdict) -> &'static str {
    match v {
        Verdict::Pass => "PASS",
        Verdict::Partial => "PARTIAL",
        Verdict::Fail => "FAIL",
    }
}

fn overall(runs: &[Diagnosis]) -> Verdict {
    if runs.iter().all(|d| d.verdict() == Verdict::Pass) {
        Verdict::Pass
    } else if runs.iter().all(|d| d.verdict() == Verdict::Fail) {
        Verdict::Fail
    } else {
        Verdict::Partial
    }
}

fn cell(t: Option<&str>) -> &str {
    t.unwrap_or("-")
}

fn main() -> Result<()> {
    let args = parse_args()?;
    let clients: Vec<&Client> = CLIENTS
        .iter()
        .filter(|c| {
            args.only
                .as_ref()
                .is_none_or(|o| o.iter().any(|k| k.eq_ignore_ascii_case(c.key)))
        })
        .collect();
    if clients.is_empty() {
        bail!(
            "--only names no known client; known: {}",
            CLIENTS.iter().map(|c| c.key).collect::<Vec<_>>().join(", ")
        );
    }
    println!(
        "Probing {} clients with {} songs ({} requests, about {} s)...",
        clients.len(),
        args.ids.len(),
        clients.len() * args.ids.len() * 3,
        clients.len() * args.ids.len() * (args.pause.as_secs() as usize + 2),
    );

    use_visitor_data(args.visitor);
    let has_visitor = args.visitor && visitor_data().is_some();
    println!(
        "Visitor id: {}",
        if has_visitor {
            "yes"
        } else if args.visitor {
            "could not be fetched"
        } else {
            "off (--no-visitor)"
        }
    );
    let mut results: Vec<(&Client, Vec<Diagnosis>)> = Vec::new();
    for c in &clients {
        let mut runs = Vec::new();
        for id in &args.ids {
            let d = diagnose(c, id);
            println!(
                "{:<32} {id} {:<8} {}",
                c.key,
                word(d.verdict()),
                if d.verdict() == Verdict::Pass {
                    d.pick.clone().unwrap_or_default()
                } else {
                    d.why()
                }
            );
            runs.push(d);
            std::thread::sleep(args.pause);
        }
        results.push((c, runs));
    }

    let mut md = String::new();
    let _ = writeln!(md, "# Pyxee stream client probe\n");
    let _ = writeln!(
        md,
        "- When: {}\n- Pyxee: {}\n- System: {} {}\n- Songs: {}\n- Visitor id: {}\n",
        now_utc(),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        args.ids.join(", "),
        if has_visitor {
            "used"
        } else if args.visitor {
            "could not be fetched, so none was sent"
        } else {
            "off (--no-visitor)"
        }
    );
    let _ = writeln!(
        md,
        "PASS: the stream opened at its start and in its middle. PARTIAL: it opened for some songs or only at the start. FAIL: no stream.\n"
    );
    let _ = writeln!(
        md,
        "## Verdicts\n\n| Client | In ladder | Verdict | Passed | Best format | Why not |\n|---|---|---|---|---|---|"
    );
    for (c, runs) in &results {
        let v = overall(runs);
        let passed = runs.iter().filter(|d| d.verdict() == Verdict::Pass).count();
        let pick = runs
            .iter()
            .find_map(|d| d.pick.clone())
            .unwrap_or_else(|| "-".into());
        let why = if v == Verdict::Pass {
            String::new()
        } else {
            runs.iter()
                .find(|d| d.verdict() != Verdict::Pass)
                .map_or_default(Diagnosis::why)
        };
        let _ = writeln!(
            md,
            "| {} | {} | {} | {}/{} | {} | {} |",
            c.key,
            if c.ladder { "yes" } else { "no" },
            word(v),
            passed,
            runs.len(),
            pick,
            why.replace('|', "/")
        );
    }

    let good: Vec<&str> = results
        .iter()
        .filter(|(c, runs)| c.ladder && runs.iter().any(|d| d.verdict() == Verdict::Pass))
        .map(|(c, _)| c.key)
        .collect();
    let _ = writeln!(md, "\n## Songs\n");
    let _ = writeln!(
        md,
        "| Song | Clients that passed | Asked to prove it is not a bot |\n|---|---|---|"
    );
    for (i, id) in args.ids.iter().enumerate() {
        let passed = results
            .iter()
            .filter(|(_, r)| r[i].verdict() == Verdict::Pass)
            .count();
        let bot = results
            .iter()
            .filter(|(_, r)| r[i].why().to_lowercase().contains("not a bot"))
            .count();
        let _ = writeln!(
            md,
            "| {id} | {passed}/{} | {bot}/{} |",
            results.len(),
            results.len()
        );
    }
    let _ = writeln!(
        md,
        "\nA song every client was asked to prove it is not a bot for is a question about the song, the network or the visitor id, not about the clients."
    );
    let _ = writeln!(md, "\n## Recommendation\n");
    if good.is_empty() {
        let _ = writeln!(
            md,
            "No client of the ladder opened a stream here. Keep yt-dlp installed: it is what plays songs now."
        );
    } else {
        let _ = writeln!(
            md,
            "Clients of the ladder that opened a stream for at least one song, in the order Pyxee tries them:\n\n```\nPYXEE_STREAM_CLIENTS={}\n```",
            good.join(",")
        );
    }
    let outside: Vec<&str> = results
        .iter()
        .filter(|(c, runs)| !c.ladder && overall(runs) == Verdict::Pass)
        .map(|(c, _)| c.key)
        .collect();
    if !outside.is_empty() {
        let _ = writeln!(
            md,
            "\nAlso passed, but not in the default ladder (it can be named in `PYXEE_STREAM_CLIENTS`): {}.",
            outside.join(", ")
        );
    }
    let loud = results
        .iter()
        .flat_map(|(_, runs)| runs.iter())
        .filter(|d| d.verdict() == Verdict::Pass)
        .map(|d| d.loudness_db.is_some())
        .collect::<Vec<_>>();
    let _ = writeln!(
        md,
        "\nLoudness: {} of {} passing answers carried `loudnessDb`.",
        loud.iter().filter(|b| **b).count(),
        loud.len()
    );

    let _ = writeln!(md, "\n## Details\n");
    for (c, runs) in &results {
        let _ = writeln!(md, "### {}\n", c.key);
        let _ = writeln!(
            md,
            "| Song | Verdict | Request | Playability | Audio plain/cipher | Streaming data | Pick | Length s | approxDurationMs | Preview | loudnessDb | First byte | Middle | ms |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"
        );
        for (id, d) in args.ids.iter().zip(runs) {
            let _ = writeln!(
                md,
                "| {id} | {} | {} | {} | {}/{} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                word(d.verdict()),
                d.answer,
                cell(d.playability.as_deref()).replace('|', "/"),
                d.audio_plain,
                d.audio_ciphered,
                cell(d.streaming.as_deref()),
                cell(d.pick.as_deref()),
                d.length_secs.map_or("-".into(), |l| format!("{l:.0}")),
                d.approx_ms.map_or("-".into(), |a| a.to_string()),
                if d.preview { "yes" } else { "no" },
                d.loudness_db.map_or("-".into(), |l| format!("{l:.1}")),
                cell(d.first_byte.as_deref()),
                cell(d.mid_stream.as_deref()),
                d.millis
            );
        }
        let _ = writeln!(md);
    }
    let _ = writeln!(
        md,
        "No stream address, cookie or IP address is in this report."
    );

    std::fs::write(&args.out, md).with_context(|| format!("writing {}", args.out))?;
    println!("\nReport written to {}", args.out);
    if results
        .iter()
        .all(|(_, runs)| overall(runs) == Verdict::Fail)
    {
        std::process::exit(1);
    }
    Ok(())
}
