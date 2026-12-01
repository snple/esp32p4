//! Data model for the ESP32-P4 register map.
//!
//! The same types are produced by the SVD importer (`svd_parser`) and loaded
//! from the checked-in YAML by the PAC generator. YAML is the on-disk format;
//! see `xtask/src/yaml.rs`.
#![allow(dead_code)]

use serde::{Deserialize, Deserializer, de};
use std::fmt;

/// Access type for a register or field
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub enum Access {
    #[serde(rename = "ro")]
    ReadOnly,
    #[serde(rename = "wo")]
    WriteOnly,
    #[default]
    #[serde(rename = "rw")]
    ReadWrite,
}

impl Access {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "read-only" | "ro" => Access::ReadOnly,
            "write-only" | "wo" => Access::WriteOnly,
            "read-write" | "read-writeonce" | "rw" => Access::ReadWrite,
            _ => Access::ReadWrite,
        }
    }

    pub fn rust_type(&self) -> &'static str {
        match self {
            Access::ReadOnly => "RO",
            Access::WriteOnly => "WO",
            Access::ReadWrite => "RW",
        }
    }

    /// Short form used in YAML. `rw` is the default and is usually omitted.
    pub fn short(&self) -> &'static str {
        match self {
            Access::ReadOnly => "ro",
            Access::WriteOnly => "wo",
            Access::ReadWrite => "rw",
        }
    }

    pub fn is_default(&self) -> bool {
        matches!(self, Access::ReadWrite)
    }
}

/// Inclusive bit range of a field, written as `lsb` or `msb:lsb` in YAML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitRange {
    pub msb: u32,
    pub lsb: u32,
}

impl BitRange {
    pub const fn new(msb: u32, lsb: u32) -> Self {
        Self { msb, lsb }
    }

    pub const fn width(self) -> u32 {
        self.msb - self.lsb + 1
    }
}

impl<'de> Deserialize<'de> for BitRange {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(BitRangeVisitor)
    }
}

struct BitRangeVisitor;

impl<'de> de::Visitor<'de> for BitRangeVisitor {
    type Value = BitRange;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a bit number or an `msb:lsb` range")
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
        let bit = u32::try_from(value).map_err(E::custom)?;
        Ok(BitRange::new(bit, bit))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
        let bit = u32::try_from(value).map_err(E::custom)?;
        Ok(BitRange::new(bit, bit))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        match value.split_once(':') {
            Some((msb, lsb)) => {
                let msb = msb.trim().parse().map_err(E::custom)?;
                let lsb = lsb.trim().parse().map_err(E::custom)?;
                Ok(BitRange::new(msb, lsb))
            }
            None => {
                let bit = value.trim().parse().map_err(E::custom)?;
                Ok(BitRange::new(bit, bit))
            }
        }
    }
}

/// A bit field within a register
#[derive(Debug, Clone, Deserialize)]
pub struct Field {
    pub name: String,
    pub bits: BitRange,
    #[serde(default)]
    pub access: Access,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub values: Vec<EnumValue>,
}

impl Field {
    /// Get the bit mask for this field
    pub fn mask(&self) -> u32 {
        (((1u64 << self.bits.width()) - 1) as u32) << self.bits.lsb
    }

    /// Get the width of this field in bits
    pub fn width(&self) -> u32 {
        self.bits.width()
    }
}

/// An enumerated value for a field
#[derive(Debug, Clone, Deserialize)]
pub struct EnumValue {
    pub name: String,
    #[serde(deserialize_with = "hex::deserialize")]
    pub value: u32,
    #[serde(default)]
    pub description: String,
}

/// A hardware register
#[derive(Debug, Clone, Deserialize)]
pub struct Register {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(deserialize_with = "hex::deserialize")]
    pub offset: u32,
    #[serde(default, deserialize_with = "opt_hex::deserialize")]
    pub reset: Option<u32>,
    #[serde(default)]
    pub access: Access,
    /// `[count, stride]` when this register is a `%s` array.
    #[serde(default)]
    pub dim: Option<Dim>,
    /// Inclusive `(first, last)` indices for `dim`.
    #[serde(default)]
    pub index: Option<(u32, u32)>,
    #[serde(default)]
    pub fields: Vec<Field>,
}

/// Register array shape: element count and byte stride between elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(from = "(u32, u32)")]
pub struct Dim {
    pub count: u32,
    pub stride: u32,
}

impl From<(u32, u32)> for Dim {
    fn from((count, stride): (u32, u32)) -> Self {
        Self { count, stride }
    }
}

/// An interrupt definition
#[derive(Debug, Clone)]
pub struct Interrupt {
    pub name: String,
    pub value: u32,
    pub description: String,
}

/// A complete peripheral (register block)
#[derive(Debug, Clone, Deserialize)]
pub struct Peripheral {
    /// Filled from the surrounding mapping key when loading YAML.
    #[serde(skip)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, deserialize_with = "opt_hex::deserialize")]
    pub base: Option<u32>,
    #[serde(default)]
    pub derived: Option<String>,
    #[serde(default, deserialize_with = "interrupts::deserialize")]
    pub interrupts: Vec<Interrupt>,
    #[serde(default)]
    pub registers: Vec<Register>,
}

impl Peripheral {
    pub fn module_name(&self) -> String {
        self.name.to_lowercase()
    }
}

impl Register {
    /// Expand this register into `(offset, name, description)` tuples.
    ///
    /// Array registers use `%s` (or `[%s]`) in the name, e.g. `GPIO%s` or
    /// `IV_MEM[%s]`, plus `dim: [count, stride]`. A non-array register returns
    /// exactly one entry.
    pub fn expanded(&self) -> Vec<(u32, String, String)> {
        match self.dim {
            None => vec![(self.offset, self.name.clone(), self.description.clone())],
            Some(dim) => {
                let (first, last) = self.index.unwrap_or((0, dim.count.saturating_sub(1)));
                (first..=last)
                    .map(|i| {
                        let suffix = i.to_string();
                        let name = if self.name.contains("%s") {
                            self.name.replace("%s", &suffix)
                        } else {
                            format!("{}{}", self.name, suffix)
                        };
                        let desc = self.description.replace("%s", &suffix);
                        (self.offset + (i - first) * dim.stride, name, desc)
                    })
                    .collect()
            }
        }
    }
}

/// The complete register map.
#[derive(Debug, Deserialize)]
pub struct Device {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(deserialize_with = "peripheral_map::deserialize")]
    pub peripherals: Vec<Peripheral>,
}

/// Deserialize a `0x`-prefixed hexadecimal integer.
///
/// `serde_yaml_ng` already turns an unquoted `0x10` into the number 16 before
/// the visitor runs, so both that and a quoted `'0x10'` are accepted.
mod hex {
    use serde::Deserializer;
    use serde::de::{self, Visitor};
    use std::fmt;

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
        deserializer.deserialize_any(HexVisitor)
    }

    struct HexVisitor;

    impl<'de> Visitor<'de> for HexVisitor {
        type Value = u32;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("a hexadecimal integer such as 0x4000_0000")
        }

        fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
            u32::try_from(value).map_err(E::custom)
        }

        fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
            u32::try_from(value).map_err(E::custom)
        }

        fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
            let value = value.trim();
            let digits = value
                .strip_prefix("0x")
                .or_else(|| value.strip_prefix("0X"))
                .ok_or_else(|| E::custom(format!("expected a 0x-prefixed integer, got {value}")))?;
            u32::from_str_radix(digits, 16)
                .map_err(|_| E::custom(format!("invalid hexadecimal integer: {value}")))
        }
    }
}

/// Same as [`hex`], for optional fields.
mod opt_hex {
    use serde::Deserializer;

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<u32>, D::Error> {
        super::hex::deserialize(deserializer).map(Some)
    }
}

/// Interrupts are stored as a `name: source number` map.
mod interrupts {
    use super::Interrupt;
    use serde::Deserializer;
    use serde::de::{MapAccess, Visitor};
    use std::fmt;

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<Interrupt>, D::Error> {
        deserializer.deserialize_map(InterruptMap)
    }

    struct InterruptMap;

    impl<'de> Visitor<'de> for InterruptMap {
        type Value = Vec<Interrupt>;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("a map of interrupt names to source numbers")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut interrupts = Vec::new();
            while let Some((name, value)) = map.next_entry::<String, u32>()? {
                interrupts.push(Interrupt {
                    name,
                    value,
                    description: String::new(),
                });
            }
            Ok(interrupts)
        }
    }
}

/// Peripherals are keyed by name; the key is copied into `Peripheral::name`.
mod peripheral_map {
    use super::Peripheral;
    use serde::Deserializer;
    use serde::de::{MapAccess, Visitor};
    use std::fmt;

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<Peripheral>, D::Error> {
        deserializer.deserialize_map(PeripheralMap)
    }

    struct PeripheralMap;

    impl<'de> Visitor<'de> for PeripheralMap {
        type Value = Vec<Peripheral>;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("a map of peripheral names to definitions")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut peripherals = Vec::new();
            while let Some((name, mut peripheral)) = map.next_entry::<String, Peripheral>()? {
                peripheral.name = name;
                peripherals.push(peripheral);
            }
            Ok(peripherals)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_dim_index_from_one() {
        let reg = Register {
            name: "FUNC%s_IN_SEL_CFG".to_string(),
            description: "input %s".to_string(),
            offset: 0x15c,
            reset: None,
            access: Access::ReadWrite,
            fields: Vec::new(),
            dim: Some(Dim {
                count: 254,
                stride: 4,
            }),
            index: Some((1, 254)),
        };

        let expanded = reg.expanded();
        assert_eq!(expanded.len(), 254);
        assert_eq!(
            expanded[0],
            (0x15c, "FUNC1_IN_SEL_CFG".to_string(), "input 1".to_string())
        );
        assert_eq!(
            expanded[253],
            (
                0x15c + 253 * 4,
                "FUNC254_IN_SEL_CFG".to_string(),
                "input 254".to_string()
            )
        );
    }

    #[test]
    fn expands_dim_index_defaults_to_zero() {
        let reg = Register {
            name: "GPIO%s".to_string(),
            description: String::new(),
            offset: 0x4,
            reset: None,
            access: Access::ReadWrite,
            fields: Vec::new(),
            dim: Some(Dim {
                count: 3,
                stride: 4,
            }),
            index: None,
        };

        let expanded = reg.expanded();
        assert_eq!(expanded[0].0, 0x4);
        assert_eq!(expanded[0].1, "GPIO0");
        assert_eq!(expanded[2].0, 0xc);
        assert_eq!(expanded[2].1, "GPIO2");
    }

    #[test]
    fn parses_yaml_register_map() {
        let yaml = r#"
name: TEST
peripherals:
  UART0:
    base: 0x500C0000
    interrupts:
      UART0: 32
    registers:
      - name: FIFO
        offset: 0x0
        reset: 0x600
        fields:
          - name: RXFIFO_RADDR
            bits: 5:0
          - name: TXFIFO_WR
            bits: 0
            access: wo
            description: write trigger
      - name: GPIOS
        offset: 0x10
        dim: [3, 0x4]
        index: [1, 3]
"#;

        let device: Device = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(device.name, "TEST");

        let uart = &device.peripherals[0];
        assert_eq!(uart.name, "UART0");
        assert_eq!(uart.base, Some(0x500c_0000));
        assert_eq!(uart.interrupts[0].name, "UART0");
        assert_eq!(uart.interrupts[0].value, 32);

        let fifo = &uart.registers[0];
        assert_eq!(fifo.reset, Some(0x600));
        assert_eq!(fifo.fields[0].bits, BitRange::new(5, 0));
        assert_eq!(fifo.fields[0].access, Access::ReadWrite);
        assert_eq!(fifo.fields[1].access, Access::WriteOnly);

        let gpios = &uart.registers[1];
        assert_eq!(
            gpios.dim,
            Some(Dim {
                count: 3,
                stride: 4
            })
        );
        assert_eq!(gpios.index, Some((1, 3)));
    }
}
