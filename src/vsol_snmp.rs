use snmp2::{Oid, SyncSession, Value};
use std::net::Ipv4Addr;
use std::time::Duration;

const PHASE_STATUS: &[u64] = &[1, 3, 6, 1, 4, 1, 37950, 1, 1, 6, 1, 1, 1, 1, 5];
const ONU_SERIAL: &[u64] = &[1, 3, 6, 1, 4, 1, 37950, 1, 1, 6, 1, 1, 2, 1, 5];
const ONU_MODEL: &[u64] = &[1, 3, 6, 1, 4, 1, 37950, 1, 1, 6, 1, 1, 4, 1, 17];
const ONU_VERSION: &[u64] = &[1, 3, 6, 1, 4, 1, 37950, 1, 1, 6, 1, 1, 4, 1, 4];
const ONU_TEMPERATURE: &[u64] = &[1, 3, 6, 1, 4, 1, 37950, 1, 1, 6, 1, 1, 3, 1, 3];
const ONU_VOLTAGE: &[u64] = &[1, 3, 6, 1, 4, 1, 37950, 1, 1, 6, 1, 1, 3, 1, 4];
const ONU_BIAS: &[u64] = &[1, 3, 6, 1, 4, 1, 37950, 1, 1, 6, 1, 1, 3, 1, 5];
const ONU_TX_POWER: &[u64] = &[1, 3, 6, 1, 4, 1, 37950, 1, 1, 6, 1, 1, 3, 1, 6];
const ONU_RX_POWER: &[u64] = &[1, 3, 6, 1, 4, 1, 37950, 1, 1, 6, 1, 1, 3, 1, 7];
const ONU_DISTANCE: &[u64] = &[1, 3, 6, 1, 4, 1, 37950, 1, 1, 6, 1, 1, 12, 1, 3];
const SYS_DESCR: &[u64] = &[1, 3, 6, 1, 2, 1, 1, 1, 0];

#[derive(Debug, Clone, Default)]
pub struct VsolOnuReport {
    pub olt_system_description: Option<String>,
    pub phase_status: Option<i64>,
    pub serial: Option<String>,
    pub model: Option<String>,
    pub software_version: Option<String>,
    pub rx_power_dbm: Option<f64>,
    pub tx_power_dbm: Option<f64>,
    pub temperature: Option<String>,
    pub voltage: Option<String>,
    pub bias: Option<String>,
    pub distance: Option<String>,
}

pub fn validate_indexes(pon: u32, onu: u32) -> bool {
    (1..=8).contains(&pon) && (1..=128).contains(&onu)
}

pub fn indexed_oid(base: &[u64], pon: u32, onu: u32) -> Vec<u64> {
    let mut oid = Vec::with_capacity(base.len() + 2);
    oid.extend_from_slice(base);
    oid.push(u64::from(pon));
    oid.push(u64::from(onu));
    oid
}

pub fn parse_optical_value(bytes: &[u8]) -> Option<f64> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    let value = text.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

pub fn phase_status_label(status: i64) -> &'static str {
    match status {
        0 => "Logging",
        1 => "LOS",
        2 => "Sync MIB",
        3 => "Working",
        4 => "Dying Gasp",
        5 => "Authentication Failed",
        6 => "Offline",
        _ => "Unknown",
    }
}

fn get_value(session: &mut SyncSession, arcs: &[u64]) -> Option<Value<'static>> {
    let oid = Oid::from(arcs).ok()?;
    let response = session.get(&oid).ok()?;
    let (_, value) = response.varbinds.next()?;
    match value {
        Value::OctetString(bytes) => Some(Value::OctetString(Box::leak(bytes.to_vec().into_boxed_slice()))),
        Value::Integer(number) => Some(Value::Integer(number)),
        Value::Unsigned32(number) => Some(Value::Unsigned32(number)),
        Value::Counter32(number) => Some(Value::Counter32(number)),
        Value::Counter64(number) => Some(Value::Counter64(number)),
        _ => None,
    }
}

fn value_text(value: Value<'_>) -> Option<String> {
    match value {
        Value::OctetString(bytes) => {
            let text = String::from_utf8_lossy(bytes).trim().to_owned();
            (!text.is_empty()).then_some(text)
        }
        Value::Integer(number) => Some(number.to_string()),
        Value::Unsigned32(number) => Some(number.to_string()),
        Value::Counter32(number) => Some(number.to_string()),
        Value::Counter64(number) => Some(number.to_string()),
        _ => None,
    }
}

fn get_text(session: &mut SyncSession, arcs: &[u64]) -> Option<String> {
    value_text(get_value(session, arcs)?)
}

fn get_integer(session: &mut SyncSession, arcs: &[u64]) -> Option<i64> {
    match get_value(session, arcs)? {
        Value::Integer(number) => Some(number),
        Value::Unsigned32(number) => Some(i64::from(number)),
        Value::Counter32(number) => Some(i64::from(number)),
        _ => None,
    }
}

fn get_optical(session: &mut SyncSession, arcs: &[u64]) -> Option<f64> {
    let value = get_value(session, arcs)?;
    match value {
        Value::OctetString(bytes) => parse_optical_value(bytes),
        other => value_text(other)?.parse::<f64>().ok().filter(|v| v.is_finite()),
    }
}

pub fn read_onu(
    olt_ip: &str,
    community: &str,
    pon: u32,
    onu: u32,
) -> Result<VsolOnuReport, String> {
    if !validate_indexes(pon, onu) {
        return Err("PON index must be 1–8 and ONU index must be 1–128.".to_owned());
    }
    let address = olt_ip
        .trim()
        .parse::<Ipv4Addr>()
        .map_err(|_| "Enter a valid OLT IPv4 address.".to_owned())?;
    if community.is_empty() || community.len() > 255 {
        return Err("Enter the configured read-only SNMP community.".to_owned());
    }

    let target = format!("{address}:161");
    let mut session = SyncSession::new_v2c(
        &target,
        community.as_bytes(),
        Some(Duration::from_millis(1200)),
        0,
    )
    .map_err(|_| "Could not open the SNMP session. Check OLT IP and SNMP settings.".to_owned())?;

    let index = |base: &[u64]| indexed_oid(base, pon, onu);
    let report = VsolOnuReport {
        olt_system_description: get_text(&mut session, SYS_DESCR),
        phase_status: get_integer(&mut session, &index(PHASE_STATUS)),
        serial: get_text(&mut session, &index(ONU_SERIAL)),
        model: get_text(&mut session, &index(ONU_MODEL)),
        software_version: get_text(&mut session, &index(ONU_VERSION)),
        rx_power_dbm: get_optical(&mut session, &index(ONU_RX_POWER)),
        tx_power_dbm: get_optical(&mut session, &index(ONU_TX_POWER)),
        temperature: get_text(&mut session, &index(ONU_TEMPERATURE)),
        voltage: get_text(&mut session, &index(ONU_VOLTAGE)),
        bias: get_text(&mut session, &index(ONU_BIAS)),
        distance: get_text(&mut session, &index(ONU_DISTANCE)),
    };

    let any_onu_value = report.phase_status.is_some()
        || report.serial.is_some()
        || report.model.is_some()
        || report.rx_power_dbm.is_some()
        || report.tx_power_dbm.is_some();
    if report.olt_system_description.is_none() && !any_onu_value {
        return Err("No SNMP response received. Check reachability, SNMP version and read-only community.".to_owned());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_vsol_pon_and_onu_indexes() {
        assert!(validate_indexes(1, 1));
        assert!(validate_indexes(8, 128));
        assert!(!validate_indexes(0, 1));
        assert!(!validate_indexes(9, 1));
        assert!(!validate_indexes(1, 0));
        assert!(!validate_indexes(1, 129));
    }

    #[test]
    fn appends_two_table_indexes_to_the_base_oid() {
        assert_eq!(
            indexed_oid(&[1, 3, 6, 1, 4], 4, 10),
            vec![1, 3, 6, 1, 4, 4, 10]
        );
    }

    #[test]
    fn maps_documented_vsol_phase_status_values() {
        assert_eq!(phase_status_label(0), "Logging");
        assert_eq!(phase_status_label(1), "LOS");
        assert_eq!(phase_status_label(2), "Sync MIB");
        assert_eq!(phase_status_label(3), "Working");
        assert_eq!(phase_status_label(4), "Dying Gasp");
        assert_eq!(phase_status_label(5), "Authentication Failed");
        assert_eq!(phase_status_label(6), "Offline");
        assert_eq!(phase_status_label(99), "Unknown");
    }

    #[test]
    fn parses_signed_decimal_optical_values() {
        assert_eq!(parse_optical_value(b"-21.08"), Some(-21.08));
        assert_eq!(parse_optical_value(b"-7"), Some(-7.0));
    }

    #[test]
    fn rejects_invalid_optical_values() {
        assert_eq!(parse_optical_value(b"not-a-number"), None);
        assert_eq!(parse_optical_value(b"NaN"), None);
        assert_eq!(parse_optical_value(b"inf"), None);
        assert_eq!(parse_optical_value(b""), None);
    }
}
