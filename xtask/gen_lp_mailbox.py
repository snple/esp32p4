#!/usr/bin/env python3
"""Generate the LP mailbox SVD fragment.

The vendor SVD (`esp32p4.svd`) has no LP mailbox peripheral, so neither the HP
side nor the LP side can reach it through the PAC. The register set comes from
TRM chapter 24 ("LP 信箱控制器"), table 24.4: sixteen message registers at
0x00..0x3c, a clock gate at 0x60, and one interrupt bank per core at
0x40..0x5c.

Run from the repository root:

    python3 xtask/gen_lp_mailbox.py
    cargo xtask gen-pac

The generated `lp_mailbox.svd` next to the vendor `esp32p4.svd` is committed,
so Python is not needed for a normal build.
"""

import os

OUT_DEFAULT = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "lp_mailbox.svd"
)

BASE_ADDRESS = "0x50118000"
MESSAGES = 16

HEADER = """<?xml version="1.0" encoding="UTF-8"?>
<device schemaVersion="1.1">
  <vendor>ESPRESSIF SYSTEMS (SHANGHAI) CO., LTD.</vendor>
  <vendorID>ESPRESSIF</vendorID>
  <name>ESP32-P4</name>
  <version>2</version>
  <description>ESP32-P4 LP mailbox (extracted from the TRM)</description>
  <peripherals>
    <peripheral>
      <name>LP_MB</name>
      <description>LP mailbox controller (TRM chapter 24)</description>
      <groupName>LP_MB</groupName>
      <baseAddress>{base}</baseAddress>
      <registers>
"""

FOOTER = """      </registers>
    </peripheral>
  </peripherals>
</device>
"""


def message_register():
    return """        <register>
          <name>MB_MESSAGE%s</name>
          <description>Message register %s, one 32-bit word per channel</description>
          <addressOffset>0x0</addressOffset>
          <dim>16</dim>
          <dimIncrement>0x4</dimIncrement>
          <size>0x20</size>
          <access>read-write</access>
          <resetValue>0x00000000</resetValue>
          <fields>
            <field>
              <name>DATA</name>
              <description>Message payload</description>
              <bitOffset>0</bitOffset>
              <bitWidth>32</bitWidth>
              <access>read-write</access>
            </field>
          </fields>
        </register>
"""


def bit_fields():
    out = []
    for index in range(MESSAGES):
        out.append(
            """            <field>
              <name>MESSAGE{n}</name>
              <description>Message {n} was written by the other core</description>
              <bitOffset>{n}</bitOffset>
              <bitWidth>1</bitWidth>
            </field>
""".format(n=index)
        )
    return "".join(out)


def interrupt_register(name, offset, access, description):
    return """        <register>
          <name>{name}</name>
          <description>{description}</description>
          <addressOffset>{offset}</addressOffset>
          <size>0x20</size>
          <access>{access}</access>
          <resetValue>0x00000000</resetValue>
          <fields>
{fields}          </fields>
        </register>
""".format(
        name=name, offset=offset, access=access, description=description, fields=bit_fields()
    )


def clk_en_register():
    return """        <register>
          <name>MB_REG_CLK_EN</name>
          <description>Register clock gate</description>
          <addressOffset>0x60</addressOffset>
          <size>0x20</size>
          <access>read-write</access>
          <resetValue>0x00000001</resetValue>
          <fields>
            <field>
              <name>CLK_EN</name>
              <description>1: the register clock runs freely; 0: gated</description>
              <bitOffset>0</bitOffset>
              <bitWidth>1</bitWidth>
              <access>read-write</access>
            </field>
          </fields>
        </register>
"""


def main():
    out = [HEADER.format(base=BASE_ADDRESS), message_register()]
    # One bank per core: writing a message sets the bit on both sides, so each
    # side enables and clears only what it consumes.
    out.append(interrupt_register("MB_LP_INT_RAW", "0x40", "read-only",
                                  "LP interrupt raw status"))
    out.append(interrupt_register("MB_LP_INT_ST", "0x44", "read-only",
                                  "LP interrupt status after the enable mask"))
    out.append(interrupt_register("MB_LP_INT_ENA", "0x48", "read-write",
                                  "LP interrupt enable"))
    out.append(interrupt_register("MB_LP_INT_CLR", "0x4c", "write-only",
                                  "LP interrupt clear"))
    out.append(interrupt_register("MB_HP_INT_RAW", "0x50", "read-only",
                                  "HP interrupt raw status"))
    out.append(interrupt_register("MB_HP_INT_ST", "0x54", "read-only",
                                  "HP interrupt status after the enable mask"))
    out.append(interrupt_register("MB_HP_INT_ENA", "0x58", "read-write",
                                  "HP interrupt enable"))
    out.append(interrupt_register("MB_HP_INT_CLR", "0x5c", "write-only",
                                  "HP interrupt clear"))
    out.append(clk_en_register())
    out.append(FOOTER)

    with open(OUT_DEFAULT, "w", encoding="utf-8") as handle:
        handle.write("".join(out))
    print("wrote", OUT_DEFAULT)


if __name__ == "__main__":
    main()
