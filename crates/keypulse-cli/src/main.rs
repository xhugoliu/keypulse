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
        Some("devices") => devices_command(&args[2..]),
        Some("replay") => replay_command(&args[2..]),
        Some("-h") | Some("--help") | None => {
            print_help();
            Ok(())
        }
        Some(command) => Err(CliError::Usage(format!("unknown command `{command}`"))),
    }
}

fn devices_command(args: &[String]) -> Result<(), CliError> {
    if !args.is_empty() {
        return Err(CliError::Usage("usage: keypulse-cli devices".to_string()));
    }

    let usb_devices = probe_usb_devices()?;
    let candidates = usb_devices
        .iter()
        .filter(|device| device.is_keyboard_candidate())
        .collect::<Vec<_>>();
    let serial_ports = list_serial_ports()?;

    print_device_probe(&candidates, &serial_ports);
    Ok(())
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
    println!("  keypulse-cli devices");
    println!("  keypulse-cli replay [minix-insight.sqlite3|events.csv]");
    println!();
    println!("Commands:");
    println!("  devices  Probe host-visible USB and serial keyboard candidates");
    println!("  replay   Replay minix-insight SQLite or raw event CSV data");
    println!();
    println!("When no path is provided, replay uses:");
    println!("  ~/Library/Application Support/Minix Insight/minix-insight.sqlite3");
}

fn probe_usb_devices() -> Result<Vec<UsbDevice>, CliError> {
    let output = Command::new("ioreg")
        .args(["-p", "IOUSB", "-l", "-w", "0"])
        .output()
        .map_err(CliError::Io)?;

    if !output.status.success() {
        return Err(CliError::ExternalCommand {
            command: "ioreg -p IOUSB -l -w 0".to_string(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }

    let stdout = String::from_utf8(output.stdout)?;
    Ok(parse_ioreg_usb_devices(&stdout))
}

fn list_serial_ports() -> Result<Vec<PathBuf>, CliError> {
    let mut ports = Vec::new();
    for entry in fs::read_dir("/dev")? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if (name.starts_with("cu.") || name.starts_with("tty."))
            && (name.contains("usb") || name.contains("modem"))
        {
            ports.push(entry.path());
        }
    }
    ports.sort();
    Ok(ports)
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct UsbDevice {
    registry_name: String,
    product: Option<String>,
    manufacturer: Option<String>,
    vendor_id: Option<u16>,
    product_id: Option<u16>,
    serial: Option<String>,
    location_id: Option<u64>,
}

impl UsbDevice {
    fn new(registry_name: String) -> Self {
        Self {
            registry_name,
            product: None,
            manufacturer: None,
            vendor_id: None,
            product_id: None,
            serial: None,
            location_id: None,
        }
    }

    fn is_keyboard_candidate(&self) -> bool {
        let haystack = format!(
            "{} {} {}",
            self.registry_name,
            self.product.as_deref().unwrap_or_default(),
            self.manufacturer.as_deref().unwrap_or_default()
        )
        .to_ascii_lowercase();

        matches!(
            (self.vendor_id, self.product_id),
            (Some(0x1d50), Some(0x615e)) | (Some(0x5262), Some(0x4e4b))
        ) || haystack.contains("pskeeb")
            || haystack.contains("zmk")
            || haystack.contains("minix")
            || haystack.contains("x.tips")
    }

    fn profile_hint(&self) -> Option<&'static str> {
        if self.is_minix_vid_pid() || self.device_text().contains("mini.x") {
            Some("xtips-minix")
        } else if matches!(
            (self.vendor_id, self.product_id),
            (Some(0x1d50), Some(0x615e))
        ) || self.device_text().contains("pskeeb")
        {
            Some("pskeeb5")
        } else {
            None
        }
    }

    fn minix_endpoint_hint(&self) -> Option<MiniXEndpointHint> {
        if !self.is_minix_vid_pid() && !self.device_text().contains("mini.x") {
            return None;
        }

        let text = self.device_text();
        if text.contains("mini.x-103") {
            Some(MiniXEndpointHint::Controller103)
        } else if text.contains("mini.x-072") {
            Some(MiniXEndpointHint::Controller072)
        } else if text.contains("mini.x-c") {
            Some(MiniXEndpointHint::Controller072Candidate)
        } else {
            Some(MiniXEndpointHint::Unknown)
        }
    }

    fn is_minix_vid_pid(&self) -> bool {
        matches!(
            (self.vendor_id, self.product_id),
            (Some(0x5262), Some(0x4e4b))
        )
    }

    fn device_text(&self) -> String {
        format!(
            "{} {} {}",
            self.registry_name,
            self.product.as_deref().unwrap_or_default(),
            self.manufacturer.as_deref().unwrap_or_default()
        )
        .to_ascii_lowercase()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MiniXEndpointHint {
    Controller103,
    Controller072,
    Controller072Candidate,
    Unknown,
}

impl MiniXEndpointHint {
    fn label(self) -> &'static str {
        match self {
            Self::Controller103 => "stm32f103_controller",
            Self::Controller072 => "stm32f072_controller",
            Self::Controller072Candidate => "stm32f072_or_companion_controller",
            Self::Unknown => "unknown_minix_controller",
        }
    }

    fn key_event_hint(self) -> &'static str {
        match self {
            Self::Controller103 => "legacy_ks_validated_with_live_capture",
            Self::Controller072 => "legacy_ks_requires_072c_firmware_validation",
            Self::Controller072Candidate => {
                "raw_hid_visible_but_legacy_ks_not_seen_likely_072c_unflashed"
            }
            Self::Unknown => "verify_live_capture_before_recording",
        }
    }
}

fn parse_ioreg_usb_devices(output: &str) -> Vec<UsbDevice> {
    let mut devices = Vec::new();
    let mut current: Option<UsbDevice> = None;

    for line in output.lines() {
        if let Some(name) = parse_ioreg_device_name(line) {
            if let Some(device) = current.take() {
                devices.push(device);
            }
            current = Some(UsbDevice::new(name));
            continue;
        }

        let Some(device) = current.as_mut() else {
            continue;
        };

        if device.product.is_none() {
            device.product = property_string(line, "USB Product Name")
                .or_else(|| property_string(line, "kUSBProductString"));
        }
        if device.manufacturer.is_none() {
            device.manufacturer = property_string(line, "USB Vendor Name")
                .or_else(|| property_string(line, "kUSBVendorString"));
        }
        if device.serial.is_none() {
            device.serial = property_string(line, "USB Serial Number");
        }
        if device.vendor_id.is_none() {
            device.vendor_id =
                property_u64(line, "idVendor").and_then(|value| u16::try_from(value).ok());
        }
        if device.product_id.is_none() {
            device.product_id =
                property_u64(line, "idProduct").and_then(|value| u16::try_from(value).ok());
        }
        if device.location_id.is_none() {
            device.location_id = property_u64(line, "locationID");
        }
    }

    if let Some(device) = current {
        devices.push(device);
    }

    devices
}

fn parse_ioreg_device_name(line: &str) -> Option<String> {
    let start = line.find("+-o ")? + 4;
    let rest = &line[start..];
    let name = rest.split('@').next()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn property_string(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\" = ");
    let start = line.find(&needle)? + needle.len();
    let rest = line[start..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn property_u64(line: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\" = ");
    let start = line.find(&needle)? + needle.len();
    let rest = line[start..].trim_start();
    let value = rest
        .split(|ch: char| !ch.is_ascii_hexdigit() && ch != 'x' && ch != 'X')
        .find(|part| !part.is_empty())?;

    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).ok()
    } else {
        value.parse().ok()
    }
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

fn print_device_probe(usb_devices: &[&UsbDevice], serial_ports: &[PathBuf]) {
    println!("KeyPulse device probe");
    println!("usb_candidates:");
    if usb_devices.is_empty() {
        println!("  none");
    } else {
        for device in usb_devices {
            println!("  - registry_name: {}", device.registry_name);
            println!(
                "    product: {}",
                device.product.as_deref().unwrap_or("unknown")
            );
            println!(
                "    manufacturer: {}",
                device.manufacturer.as_deref().unwrap_or("unknown")
            );
            println!("    vendor_id: {}", hex_or_unknown(device.vendor_id));
            println!("    product_id: {}", hex_or_unknown(device.product_id));
            println!(
                "    serial: {}",
                device.serial.as_deref().unwrap_or("unknown")
            );
            println!(
                "    location_id: {}",
                device
                    .location_id
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "unknown".to_string())
            );
            if let Some(profile) = device.profile_hint() {
                println!("    profile_hint: {profile}");
            }
            if let Some(endpoint) = device.minix_endpoint_hint() {
                println!("    endpoint_hint: {}", endpoint.label());
                println!("    key_event_hint: {}", endpoint.key_event_hint());
            }
        }
    }

    println!("serial_ports:");
    if serial_ports.is_empty() {
        println!("  none");
    } else {
        for port in serial_ports {
            println!("  - {}", port.display());
        }
    }
}

fn hex_or_unknown(value: Option<u16>) -> String {
    value
        .map(|value| format!("0x{value:04x}"))
        .unwrap_or_else(|| "unknown".to_string())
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

    #[test]
    fn parses_ioreg_usb_device_properties() {
        let output = r#"
        | +-o pskeeb5@01100000  <class IOUSBHostDevice>
        |   {
        |     "USB Product Name" = "pskeeb5"
        |     "USB Vendor Name" = "ZMK Project"
        |     "idVendor" = 7504
        |     "idProduct" = 24926
        |     "USB Serial Number" = "9C4EAD4CBB1F7BC4"
        |     "locationID" = 17825792
        |   }
        "#;

        let devices = parse_ioreg_usb_devices(output);

        assert_eq!(
            devices,
            vec![UsbDevice {
                registry_name: "pskeeb5".to_string(),
                product: Some("pskeeb5".to_string()),
                manufacturer: Some("ZMK Project".to_string()),
                vendor_id: Some(0x1d50),
                product_id: Some(0x615e),
                serial: Some("9C4EAD4CBB1F7BC4".to_string()),
                location_id: Some(17_825_792),
            }]
        );
        assert!(devices[0].is_keyboard_candidate());
    }

    #[test]
    fn classifies_minix_split_endpoint_products() {
        let main = UsbDevice {
            registry_name: "X.Tips mini.X-103 Keyboard".to_string(),
            product: Some("X.Tips mini.X-103 Keyboard".to_string()),
            manufacturer: Some("umux.com".to_string()),
            vendor_id: Some(0x5262),
            product_id: Some(0x4e4b),
            serial: Some("vial:f64c2b3c".to_string()),
            location_id: None,
        };
        let companion = UsbDevice {
            registry_name: "X.Tips mini.X-c Keyboard".to_string(),
            product: Some("X.Tips mini.X-c Keyboard".to_string()),
            manufacturer: Some("umux.com".to_string()),
            vendor_id: Some(0x5262),
            product_id: Some(0x4e4b),
            serial: Some("vial:f64c2b3c".to_string()),
            location_id: None,
        };

        assert_eq!(main.profile_hint(), Some("xtips-minix"));
        assert_eq!(
            main.minix_endpoint_hint(),
            Some(MiniXEndpointHint::Controller103)
        );
        assert_eq!(
            companion.minix_endpoint_hint(),
            Some(MiniXEndpointHint::Controller072Candidate)
        );
        assert_eq!(
            companion.minix_endpoint_hint().unwrap().key_event_hint(),
            "raw_hid_visible_but_legacy_ks_not_seen_likely_072c_unflashed"
        );
    }
}
