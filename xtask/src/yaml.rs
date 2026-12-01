//! Read and write the YAML register map.
//!
//! Reading uses serde (`Device` and friends in `types.rs`). Writing is done by
//! hand so the file keeps a dense, stable layout: hexadecimal numbers stay
//! unquoted, `bits` uses `msb:lsb`, default access is omitted, and register
//! arrays stay on one line.

use crate::types::*;
use anyhow::{Context, Result};
use std::fmt::{self, Write as _};
use std::path::Path;

const HEADER: &str = r#"# ESP32-P4 register map.
#
# Converted from the vendor SVD plus the blocks the vendor file leaves out
# (EMAC, TIMG timer 1, both PSRAM MSPI controllers, the LP mailbox, and
# PARL_IO's TX_CS_CFG). This file is the source of truth for
# `cargo xtask gen-pac`.
#
# Conventions:
#   base, offset, reset, value   hexadecimal (`0x...`)
#   bits                         `lsb` for one bit, `msb:lsb` for a range
#   access                       `rw` (default), `ro`, `wo`
#   dim                          `[count, byte stride]`; `%s` in the name is
#                                replaced by the index
#   index                        `[first, last]` index values for `dim`

"#;

pub fn load(path: &Path) -> Result<Device> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read register map: {}", path.display()))?;
    serde_yaml_ng::from_str(&text)
        .with_context(|| format!("Failed to parse register map: {}", path.display()))
}

pub fn to_yaml(device: &Device) -> String {
    let mut out = String::new();
    write_device(&mut out, device).expect("writing YAML to a String cannot fail");
    out
}

fn write_device(out: &mut String, device: &Device) -> fmt::Result {
    out.push_str(HEADER);
    writeln!(out, "name: {}", scalar(&device.name))?;
    if !device.description.is_empty() {
        write_scalar(out, 0, "description", &device.description)?;
    }

    out.push_str("\nperipherals:\n");
    for (i, peripheral) in device.peripherals.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        write_peripheral(out, peripheral)?;
    }
    Ok(())
}

fn write_peripheral(out: &mut String, peripheral: &Peripheral) -> fmt::Result {
    writeln!(out, "  {}:", scalar(&peripheral.name))?;
    if !peripheral.description.is_empty() {
        write_scalar(out, 4, "description", &peripheral.description)?;
    }
    if let Some(base) = peripheral.base {
        writeln!(out, "    base: {}", hex(base))?;
    }
    if let Some(derived) = &peripheral.derived {
        write_scalar(out, 4, "derived", derived)?;
    }
    if !peripheral.interrupts.is_empty() {
        writeln!(out, "    interrupts:")?;
        for interrupt in &peripheral.interrupts {
            writeln!(
                out,
                "      {}: {}",
                scalar(&interrupt.name),
                interrupt.value
            )?;
        }
    }
    if !peripheral.registers.is_empty() {
        writeln!(out, "    registers:")?;
        for register in &peripheral.registers {
            write_register(out, register)?;
        }
    }
    Ok(())
}

fn write_register(out: &mut String, register: &Register) -> fmt::Result {
    writeln!(out, "      - name: {}", scalar(&register.name))?;
    writeln!(out, "        offset: {}", hex(register.offset))?;
    if let Some(reset) = register.reset {
        writeln!(out, "        reset: {}", hex(reset))?;
    }
    if !register.access.is_default() {
        writeln!(out, "        access: {}", register.access.short())?;
    }
    if let Some(dim) = register.dim {
        writeln!(out, "        dim: [{}, {}]", dim.count, hex(dim.stride))?;
    }
    if let Some((first, last)) = register.index {
        writeln!(out, "        index: [{first}, {last}]")?;
    }
    if !register.description.is_empty() {
        write_scalar(out, 8, "description", &register.description)?;
    }
    if !register.fields.is_empty() {
        writeln!(out, "        fields:")?;
        for field in &register.fields {
            write_field(out, field)?;
        }
    }
    Ok(())
}

fn write_field(out: &mut String, field: &Field) -> fmt::Result {
    writeln!(out, "          - name: {}", scalar(&field.name))?;
    if field.bits.msb == field.bits.lsb {
        writeln!(out, "            bits: {}", field.bits.lsb)?;
    } else {
        writeln!(
            out,
            "            bits: {}:{}",
            field.bits.msb, field.bits.lsb
        )?;
    }
    if !field.access.is_default() {
        writeln!(out, "            access: {}", field.access.short())?;
    }
    if !field.description.is_empty() {
        write_scalar(out, 12, "description", &field.description)?;
    }
    if !field.values.is_empty() {
        writeln!(out, "            values:")?;
        for value in &field.values {
            writeln!(out, "              - name: {}", scalar(&value.name))?;
            writeln!(out, "                value: {}", hex(value.value))?;
            if !value.description.is_empty() {
                write_scalar(out, 16, "description", &value.description)?;
            }
        }
    }
    Ok(())
}

/// Write `key: value`, letting serde quote the scalar. Multi-line values come
/// back from serde as a literal block (`|-` plus indented lines); the
/// continuation lines are re-indented to the key's level.
fn write_scalar(out: &mut String, indent: usize, key: &str, value: &str) -> fmt::Result {
    let rendered = scalar(value);
    let mut lines = rendered.split('\n');
    out.push_str(&" ".repeat(indent));
    writeln!(out, "{}: {}", key, lines.next().unwrap_or_default())?;
    for line in lines {
        if !line.is_empty() {
            out.push_str(&" ".repeat(indent));
            out.push_str(line);
        }
        out.push('\n');
    }
    Ok(())
}

/// Quote a scalar exactly the way the YAML parser will read it back.
fn scalar(value: &str) -> String {
    let mut rendered = serde_yaml_ng::to_string(value).expect("serializing a scalar cannot fail");
    if rendered.ends_with('\n') {
        rendered.pop();
    }
    rendered
}

fn hex(value: u32) -> String {
    format!("0x{value:X}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Device {
        Device {
            name: "TEST".to_string(),
            description: "test device".to_string(),
            peripherals: vec![
                Peripheral {
                    name: "UART0".to_string(),
                    description: "UART".to_string(),
                    base: Some(0x500c_0000),
                    derived: None,
                    interrupts: vec![Interrupt {
                        name: "UART0".to_string(),
                        value: 32,
                        description: String::new(),
                    }],
                    registers: vec![
                        Register {
                            name: "FIFO".to_string(),
                            description: "FIFO register".to_string(),
                            offset: 0,
                            reset: Some(0x600),
                            access: Access::ReadWrite,
                            dim: None,
                            index: None,
                            fields: vec![
                                Field {
                                    name: "RXFIFO_RADDR".to_string(),
                                    bits: BitRange::new(5, 0),
                                    access: Access::ReadWrite,
                                    description: "read address".to_string(),
                                    values: vec![
                                        EnumValue {
                                            name: "ZERO".to_string(),
                                            value: 0,
                                            description: "empty".to_string(),
                                        },
                                        EnumValue {
                                            name: "FULL".to_string(),
                                            value: 0x3f,
                                            description: String::new(),
                                        },
                                    ],
                                },
                                Field {
                                    name: "TXFIFO_WR".to_string(),
                                    bits: BitRange::new(0, 0),
                                    access: Access::WriteOnly,
                                    description: "line one\nline two".to_string(),
                                    values: Vec::new(),
                                },
                            ],
                        },
                        Register {
                            name: "GPIO%s".to_string(),
                            description: String::new(),
                            offset: 0x10,
                            reset: None,
                            access: Access::ReadWrite,
                            dim: Some(Dim {
                                count: 3,
                                stride: 4,
                            }),
                            index: Some((1, 3)),
                            fields: Vec::new(),
                        },
                    ],
                },
                Peripheral {
                    name: "UART1".to_string(),
                    description: String::new(),
                    base: Some(0x500c_1000),
                    derived: Some("UART0".to_string()),
                    interrupts: Vec::new(),
                    registers: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn writes_dense_yaml_that_round_trips() {
        let device = sample();
        let text = to_yaml(&device);

        assert!(text.contains("    base: 0x500C0000"));
        assert!(text.contains("        offset: 0x0"));
        assert!(text.contains("        reset: 0x600"));
        assert!(text.contains("            bits: 5:0"));
        assert!(text.contains("            bits: 0\n"));
        assert!(text.contains("            access: wo"));
        assert!(text.contains("        dim: [3, 0x4]"));
        assert!(text.contains("        index: [1, 3]"));
        assert!(text.contains("              line one\n              line two"));
        assert!(text.contains("            values:\n"));
        assert!(text.contains("                value: 0x0\n"));
        assert!(text.contains("                value: 0x3F\n"));

        let reloaded: Device = serde_yaml_ng::from_str(&text).unwrap();
        assert_eq!(reloaded.name, device.name);
        let uart = &reloaded.peripherals[0];
        assert_eq!(uart.name, "UART0");
        assert_eq!(uart.base, Some(0x500c_0000));
        assert_eq!(uart.interrupts[0].value, 32);

        let derived = &reloaded.peripherals[1];
        assert_eq!(derived.name, "UART1");
        assert_eq!(derived.base, Some(0x500c_1000));
        assert_eq!(derived.derived.as_deref(), Some("UART0"));

        let fifo = &uart.registers[0];
        assert_eq!(fifo.reset, Some(0x600));
        assert_eq!(fifo.fields[0].bits, BitRange::new(5, 0));
        assert_eq!(fifo.fields[0].values[1].value, 0x3f);
        assert_eq!(fifo.fields[0].values[1].name, "FULL");
        assert_eq!(fifo.fields[1].access, Access::WriteOnly);
        assert_eq!(fifo.fields[1].description, "line one\nline two");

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
