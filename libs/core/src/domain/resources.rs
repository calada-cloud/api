use thiserror::Error;

const MAX_LENGTH: usize = 16;
const UNITS: [(&str, i64); 3] = [("Ti", 1024 * 1024), ("Gi", 1024), ("Mi", 1)];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Resources {
    pub cpu_millicores: i64,
    pub memory_mib: i64,
    pub storage_mib: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    Cpu,
    Memory,
    Storage,
}

#[derive(Debug, PartialEq, Eq, Error)]
pub enum InvalidQuantity {
    #[error("Use a number of cores, for example \"2\" or \"500m\".")]
    Cpu,
    #[error("Use a number followed by Mi, Gi or Ti, for example \"4Gi\".")]
    Bytes,
}

impl ResourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::Storage => "storage",
        }
    }

    pub fn parse(self, quantity: &str) -> Result<i64, InvalidQuantity> {
        match self {
            Self::Cpu => parse_cpu(quantity).ok_or(InvalidQuantity::Cpu),
            Self::Memory | Self::Storage => parse_bytes(quantity).ok_or(InvalidQuantity::Bytes),
        }
    }

    pub fn format(self, amount: i64) -> String {
        match self {
            Self::Cpu if amount % 1000 == 0 => (amount / 1000).to_string(),
            Self::Cpu => format!("{amount}m"),
            Self::Memory | Self::Storage => format_bytes(amount),
        }
    }
}

fn parse_cpu(quantity: &str) -> Option<i64> {
    if let Some(millicores) = quantity.strip_suffix('m') {
        return digits(millicores);
    }
    let Some((cores, decimals)) = quantity.split_once('.') else {
        return digits(quantity)?.checked_mul(1000);
    };
    if !(1..=3).contains(&decimals.len()) {
        return None;
    }
    let millicores = digits(&format!("{decimals:0<3}"))?;
    digits(cores)?.checked_mul(1000)?.checked_add(millicores)
}

fn parse_bytes(quantity: &str) -> Option<i64> {
    if quantity == "0" {
        return Some(0);
    }
    if quantity.starts_with('0') {
        return None;
    }
    let (amount, mebibytes) = UNITS
        .iter()
        .find_map(|(unit, mebibytes)| Some((quantity.strip_suffix(unit)?, mebibytes)))?;
    digits(amount)?.checked_mul(*mebibytes)
}

fn digits(text: &str) -> Option<i64> {
    let valid = (1..=MAX_LENGTH).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    valid.then(|| text.parse().ok()).flatten()
}

fn format_bytes(amount: i64) -> String {
    if amount == 0 {
        return "0".into();
    }
    UNITS
        .iter()
        .find(|(_, mebibytes)| amount % mebibytes == 0)
        .map(|(unit, mebibytes)| format!("{}{unit}", amount / mebibytes))
        .unwrap_or_else(|| format!("{amount}Mi"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantities_are_read_and_written_as_in_the_contract() {
        for (kind, text, amount, written) in [
            (ResourceKind::Cpu, "2", 2000, "2"),
            (ResourceKind::Cpu, "500m", 500, "500m"),
            (ResourceKind::Cpu, "1.5", 1500, "1500m"),
            (ResourceKind::Cpu, "0.025", 25, "25m"),
            (ResourceKind::Cpu, "1000m", 1000, "1"),
            (ResourceKind::Memory, "4Gi", 4096, "4Gi"),
            (ResourceKind::Memory, "1536Mi", 1536, "1536Mi"),
            (ResourceKind::Storage, "1024Gi", 1024 * 1024, "1Ti"),
            (ResourceKind::Storage, "0", 0, "0"),
        ] {
            assert_eq!(kind.parse(text), Ok(amount), "{text}");
            assert_eq!(kind.format(amount), written);
        }
    }

    #[test]
    fn other_quantities_are_refused() {
        for text in [
            "",
            "m",
            "-1",
            "+1",
            "1.",
            ".5",
            "1.2345",
            "1e3",
            "2 ",
            "9999999999999999",
        ] {
            assert_eq!(
                ResourceKind::Cpu.parse(text),
                Err(InvalidQuantity::Cpu),
                "{text}"
            );
        }
        for text in [
            "",
            "4",
            "4G",
            "4gi",
            "0Gi",
            "-4Gi",
            "1.5Gi",
            "Gi",
            "99999999999999Ti",
        ] {
            assert_eq!(
                ResourceKind::Memory.parse(text),
                Err(InvalidQuantity::Bytes),
                "{text}"
            );
        }
    }
}
