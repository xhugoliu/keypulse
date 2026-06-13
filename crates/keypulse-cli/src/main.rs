use std::env;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use keypulse_core::{known_profiles, KeyEvent, Profile, ProfileError, Summary, SummaryAggregator};

fn main() {
    if let Err(error) = run(env::args().collect()) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run(args: Vec<String>) -> Result<(), CliError> {
    match args.get(1).map(String::as_str) {
        Some("replay") => replay_command(&args[2..]),
        Some("-h") | Some("--help") | None => {
            print_help();
            Ok(())
        }
        Some(command) => Err(CliError::Usage(format!("unknown command `{command}`"))),
    }
}

fn replay_command(args: &[String]) -> Result<(), CliError> {
    let input = match args {
        [path] => PathBuf::from(path),
        [] => default_minix_insight_database(),
        _ => {
            return Err(CliError::Usage(
                "usage: keypulse-cli replay [minix-insight.sqlite3|events.csv]".to_string(),
            ))
        }
    };

    let profile = known_profiles::xtips_minix();
    let records = load_records(&input)?;
    let mut aggregator = SummaryAggregator::new(profile.clone());
    let mut skipped_rows = 0_u64;

    for record in &records {
        match record.to_key_event(&profile) {
            Ok(event) => aggregator.ingest(event),
            Err(ProfileError::UnknownMatrixCoordinate { .. }) => skipped_rows += 1,
        }
    }

    print_replay_summary(&input, records.len(), skipped_rows, &aggregator.summary());
    Ok(())
}

fn print_help() {
    println!("keypulse-cli");
    println!();
    println!("Usage:");
    println!("  keypulse-cli replay [minix-insight.sqlite3|events.csv]");
    println!();
    println!("When no path is provided, replay uses:");
    println!("  ~/Library/Application Support/Minix Insight/minix-insight.sqlite3");
}

fn default_minix_insight_database() -> PathBuf {
    let home = env::var_os("HOME").unwrap_or_else(|| ".".into());
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("Minix Insight")
        .join("minix-insight.sqlite3")
}

fn load_records(path: &Path) -> Result<Vec<LegacyCsvRecord>, CliError> {
    match path.extension().and_then(OsStr::to_str) {
        Some("sqlite") | Some("sqlite3") | Some("db") => load_sqlite_records(path),
        _ => load_csv_records(path),
    }
}

fn load_sqlite_records(path: &Path) -> Result<Vec<LegacyCsvRecord>, CliError> {
    let query = "SELECT host_time_iso,host_time_ns,qmk_time_ms,seq,row,col,pressed,layer,keycode FROM events ORDER BY host_time_ns ASC, id ASC;";
    let output = Command::new("sqlite3")
        .arg("-header")
        .arg("-csv")
        .arg(path)
        .arg(query)
        .output()
        .map_err(CliError::Io)?;

    if !output.status.success() {
        return Err(CliError::ExternalCommand {
            command: "sqlite3".to_string(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }

    let stdout = String::from_utf8(output.stdout)?;
    parse_legacy_csv(&stdout)
}

fn load_csv_records(path: &Path) -> Result<Vec<LegacyCsvRecord>, CliError> {
    let content = fs::read_to_string(path)?;
    parse_legacy_csv(&content)
}

fn parse_legacy_csv(content: &str) -> Result<Vec<LegacyCsvRecord>, CliError> {
    let mut lines = content.lines();
    let Some(header) = lines.next() else {
        return Ok(Vec::new());
    };

    let header = parse_csv_line(header);
    let expected_header = [
        "host_time_iso",
        "host_time_ns",
        "qmk_time_ms",
        "seq",
        "row",
        "col",
        "pressed",
        "layer",
        "keycode",
    ];
    if header != expected_header {
        return Err(CliError::InvalidInput(format!(
            "unsupported CSV header: {}",
            header.join(",")
        )));
    }

    let mut records = Vec::new();
    for (line_index, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }

        let fields = parse_csv_line(line);
        if fields.len() != expected_header.len() {
            return Err(CliError::InvalidInput(format!(
                "line {} has {} fields, expected {}",
                line_index + 2,
                fields.len(),
                expected_header.len()
            )));
        }

        records.push(LegacyCsvRecord::parse(line_index + 2, fields)?);
    }

    Ok(records)
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        match ch {
            '"' if in_quotes && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                fields.push(field);
                field = String::new();
            }
            other => field.push(other),
        }
    }

    fields.push(field);
    fields
}

#[derive(Debug, Clone)]
struct LegacyCsvRecord {
    qmk_time_ms: u32,
    sequence: u32,
    row: u8,
    col: u8,
    pressed: bool,
    layer: u8,
    keycode: u16,
}

impl LegacyCsvRecord {
    fn parse(line_number: usize, fields: Vec<String>) -> Result<Self, CliError> {
        Ok(Self {
            qmk_time_ms: parse_field(line_number, "qmk_time_ms", &fields[2])?,
            sequence: parse_field(line_number, "seq", &fields[3])?,
            row: parse_field(line_number, "row", &fields[4])?,
            col: parse_field(line_number, "col", &fields[5])?,
            pressed: parse_bool_field(line_number, "pressed", &fields[6])?,
            layer: parse_field(line_number, "layer", &fields[7])?,
            keycode: parse_field(line_number, "keycode", &fields[8])?,
        })
    }

    fn to_key_event(&self, profile: &Profile) -> Result<KeyEvent, ProfileError> {
        let position = profile.position_for_matrix(self.row, self.col)?;
        Ok(KeyEvent {
            sequence: self.sequence,
            header_flags: 0,
            device_time_ms: self.qmk_time_ms,
            position,
            row: Some(self.row),
            col: Some(self.col),
            pressed: self.pressed,
            active_layer: Some(self.layer),
            layer_state: None,
            keycode: Some(self.keycode),
            source_side: keypulse_core::SourceSide::Single,
            event_flags: 0,
        })
    }
}

fn parse_field<T>(line_number: usize, field: &'static str, value: &str) -> Result<T, CliError>
where
    T: std::str::FromStr,
    T::Err: fmt::Display,
{
    value.parse::<T>().map_err(|error| {
        CliError::InvalidInput(format!(
            "line {line_number}: invalid {field} value `{value}`: {error}"
        ))
    })
}

fn parse_bool_field(
    line_number: usize,
    field: &'static str,
    value: &str,
) -> Result<bool, CliError> {
    match value {
        "0" | "false" | "FALSE" => Ok(false),
        "1" | "true" | "TRUE" => Ok(true),
        _ => Err(CliError::InvalidInput(format!(
            "line {line_number}: invalid {field} value `{value}`"
        ))),
    }
}

fn print_replay_summary(path: &Path, loaded_rows: usize, skipped_rows: u64, summary: &Summary) {
    println!("KeyPulse replay summary");
    println!("input: {}", path.display());
    println!("profile: xtips-minix");
    println!("loaded_rows: {loaded_rows}");
    println!("skipped_rows: {skipped_rows}");
    println!("press_count: {}", summary.total_presses);
    println!("left_presses: {}", summary.left_presses);
    println!("right_presses: {}", summary.right_presses);
    println!("unknown_hand_presses: {}", summary.unknown_hand_presses);
    println!("active_positions: {:?}", summary.active_positions);
    println!("completed_holds: {}", summary.completed_holds);
    println!("ignored_holds: {}", summary.ignored_holds);
    println!("total_hold_ms: {}", summary.total_hold_ms);
    match summary.average_hold_ms() {
        Some(value) => println!("average_hold_ms: {value}"),
        None => println!("average_hold_ms: null"),
    }
    println!("top_positions:");
    for (position, count) in top_positions(&summary.heatmap, 10) {
        println!("  {position}: {count}");
    }
}

fn top_positions(heatmap: &[(u16, u64)], limit: usize) -> Vec<(u16, u64)> {
    let mut items = heatmap.to_vec();
    items.sort_unstable_by(
        |(left_position, left_count), (right_position, right_count)| {
            right_count
                .cmp(left_count)
                .then_with(|| left_position.cmp(right_position))
        },
    );
    items.truncate(limit);
    items
}

#[derive(Debug)]
enum CliError {
    Usage(String),
    InvalidInput(String),
    Io(io::Error),
    Utf8(std::string::FromUtf8Error),
    ExternalCommand {
        command: String,
        status: Option<i32>,
        stderr: String,
    },
}

impl fmt::Display for CliError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) | Self::InvalidInput(message) => write!(formatter, "{message}"),
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Utf8(error) => write!(formatter, "{error}"),
            Self::ExternalCommand {
                command,
                status,
                stderr,
            } => write!(
                formatter,
                "`{command}` failed with status {:?}: {stderr}",
                status
            ),
        }
    }
}

impl std::error::Error for CliError {}

impl From<io::Error> for CliError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<std::string::FromUtf8Error> for CliError {
    fn from(error: std::string::FromUtf8Error) -> Self {
        Self::Utf8(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minix_events_csv() {
        let records = parse_legacy_csv(
            "host_time_iso,host_time_ns,qmk_time_ms,seq,row,col,pressed,layer,keycode\n\
             2026-05-22T08:45:58.567Z,1779439558567011840,1320711,760,5,0,1,0,17169\n\
             2026-05-22T08:45:59.000Z,1779439558999858944,1321145,762,5,0,0,0,17169\n",
        )
        .unwrap();

        assert_eq!(records.len(), 2);
        assert!(records[0].pressed);
        assert!(!records[1].pressed);
    }

    #[test]
    fn sorts_top_positions_by_count_desc_then_position() {
        let top = top_positions(&[(3, 2), (1, 5), (2, 5), (9, 1)], 3);

        assert_eq!(top, vec![(1, 5), (2, 5), (3, 2)]);
    }
}
