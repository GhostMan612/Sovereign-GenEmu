//! Static 65,536-entry Motorola 68000 opcode decoder table (`ADR-0003`).

use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    // Group 0x0
    OriToCcr,
    OriToSr,
    AndiToCcr,
    AndiToSr,
    EoriToCcr,
    EoriToSr,
    Ori,
    Andi,
    Subi,
    Addi,
    Eori,
    Cmpi,
    BitStatic,
    BitDynamic,
    Movep,

    // Groups 0x1, 0x2, 0x3
    Move,
    Movea,

    // Group 0x4
    Negx,
    Clr,
    Neg,
    Not,
    Nbcd,
    MoveFromSr,
    MoveToCcr,
    MoveToSr,
    Swap,
    Pea,
    Ext,
    Movem,
    Tst,
    Tas,
    Illegal,
    Trap,
    Link,
    Unlk,
    MoveUsp,
    Reset,
    Nop,
    Stop,
    Rte,
    Rts,
    Trapv,
    Rtr,
    Jsr,
    Jmp,
    Chk,
    Lea,

    // Group 0x5
    Addq,
    Subq,
    Scc,
    Dbcc,

    // Group 0x6
    Bcc,

    // Group 0x7
    Moveq,

    // Group 0x8
    Or,
    Sbcd,
    Divu,
    Divs,

    // Group 0x9
    Sub,
    Suba,
    Subx,

    // Group 0xA
    LineA,

    // Group 0xB
    Cmp,
    Cmpa,
    Cmpm,
    Eor,

    // Group 0xC
    And,
    Abcd,
    Mulu,
    Muls,
    Exg,

    // Group 0xD
    Add,
    Adda,
    Addx,

    // Group 0xE
    ShiftReg,
    ShiftMem,

    // Group 0xF
    LineF,

    Unimplemented,
}

static DECODE_TABLE: OnceLock<Box<[OpKind; 65536]>> = OnceLock::new();

#[inline]
pub fn decode_opcode(opcode: u16) -> OpKind {
    let table = DECODE_TABLE.get_or_init(|| {
        let mut entries = vec![OpKind::Unimplemented; 65536];
        for (i, slot) in entries.iter_mut().enumerate() {
            *slot = classify_opcode(i as u16);
        }
        entries
            .into_boxed_slice()
            .try_into()
            .expect("65536 decode entries")
    });
    table[usize::from(opcode)]
}

#[inline]
fn is_data_ea(mode: u8, reg: u8) -> bool {
    mode != 1 && (mode != 7 || reg <= 4)
}

#[inline]
fn is_data_alterable_ea(mode: u8, reg: u8) -> bool {
    mode != 1 && (mode != 7 || reg <= 1)
}

#[inline]
fn is_mem_alterable_ea(mode: u8, reg: u8) -> bool {
    mode >= 2 && (mode != 7 || reg <= 1)
}

#[inline]
fn is_control_ea(mode: u8, reg: u8) -> bool {
    matches!(mode, 2 | 5 | 6) || (mode == 7 && reg <= 3)
}

#[inline]
fn is_valid_any_ea(mode: u8, reg: u8) -> bool {
    mode != 7 || reg <= 4
}

fn classify_opcode(op: u16) -> OpKind {
    let group = (op >> 12) & 0xF;
    let mode = ((op >> 3) & 7) as u8;
    let reg = (op & 7) as u8;

    match group {
        0x0 => classify_group0(op, mode, reg),
        0x1 => {
            let dst_mode = ((op >> 6) & 7) as u8;
            let dst_reg = ((op >> 9) & 7) as u8;
            if is_data_ea(mode, reg) && is_data_alterable_ea(dst_mode, dst_reg) {
                OpKind::Move
            } else {
                OpKind::Unimplemented
            }
        }
        0x2 | 0x3 => {
            let dst_mode = ((op >> 6) & 7) as u8;
            let dst_reg = ((op >> 9) & 7) as u8;
            if !is_valid_any_ea(mode, reg) {
                OpKind::Unimplemented
            } else if dst_mode == 1 {
                OpKind::Movea
            } else if is_data_alterable_ea(dst_mode, dst_reg) {
                OpKind::Move
            } else {
                OpKind::Unimplemented
            }
        }
        0x4 => classify_group4(op, mode, reg),
        0x5 => {
            let sz = (op >> 6) & 3;
            if sz == 3 {
                if mode == 1 {
                    OpKind::Dbcc
                } else if is_data_alterable_ea(mode, reg) {
                    OpKind::Scc
                } else {
                    OpKind::Unimplemented
                }
            } else if (mode == 1 && sz != 0) || is_data_alterable_ea(mode, reg) {
                if (op & 0x0100) == 0 {
                    OpKind::Addq
                } else {
                    OpKind::Subq
                }
            } else {
                OpKind::Unimplemented
            }
        }
        0x6 => OpKind::Bcc,
        0x7 => {
            if (op & 0x0100) == 0 {
                OpKind::Moveq
            } else {
                OpKind::Unimplemented
            }
        }
        0x8 => {
            let opmode = (op >> 6) & 7;
            match opmode {
                3 if is_data_ea(mode, reg) => OpKind::Divu,
                7 if is_data_ea(mode, reg) => OpKind::Divs,
                4 if mode == 0 || mode == 1 => OpKind::Sbcd,
                0..=2 if is_data_ea(mode, reg) => OpKind::Or,
                4..=6 if is_mem_alterable_ea(mode, reg) => OpKind::Or,
                _ => OpKind::Unimplemented,
            }
        }
        0x9 => classify_add_sub(op, mode, reg, false),
        0xA => OpKind::LineA,
        0xB => {
            let opmode = (op >> 6) & 7;
            match opmode {
                3 | 7 if is_valid_any_ea(mode, reg) => OpKind::Cmpa,
                0 if is_data_ea(mode, reg) => OpKind::Cmp,
                1 | 2 if is_valid_any_ea(mode, reg) => OpKind::Cmp,
                4..=6 if mode == 1 => OpKind::Cmpm,
                4..=6 if is_data_alterable_ea(mode, reg) => OpKind::Eor,
                _ => OpKind::Unimplemented,
            }
        }
        0xC => {
            let opmode = (op >> 6) & 7;
            if opmode == 3 && is_data_ea(mode, reg) {
                OpKind::Mulu
            } else if opmode == 7 && is_data_ea(mode, reg) {
                OpKind::Muls
            } else if opmode == 4 && (mode == 0 || mode == 1) {
                OpKind::Abcd
            } else if (opmode == 5 && (mode == 0 || mode == 1)) || (opmode == 6 && mode == 1) {
                OpKind::Exg
            } else if (opmode <= 2 && is_data_ea(mode, reg))
                || ((4..=6).contains(&opmode) && is_mem_alterable_ea(mode, reg))
            {
                OpKind::And
            } else {
                OpKind::Unimplemented
            }
        }
        0xD => classify_add_sub(op, mode, reg, true),
        0xE => {
            let sz = (op >> 6) & 3;
            if sz == 3 {
                if ((op >> 9) & 7) <= 3 && is_mem_alterable_ea(mode, reg) {
                    OpKind::ShiftMem
                } else {
                    OpKind::Unimplemented
                }
            } else {
                OpKind::ShiftReg
            }
        }
        0xF => OpKind::LineF,
        _ => OpKind::Unimplemented,
    }
}

fn classify_group0(op: u16, mode: u8, reg: u8) -> OpKind {
    match op {
        0x003C => return OpKind::OriToCcr,
        0x007C => return OpKind::OriToSr,
        0x023C => return OpKind::AndiToCcr,
        0x027C => return OpKind::AndiToSr,
        0x0A3C => return OpKind::EoriToCcr,
        0x0A7C => return OpKind::EoriToSr,
        _ => {}
    }

    if (op & 0x0100) != 0 {
        if mode == 1 {
            return OpKind::Movep;
        }
        let bit_op = (op >> 6) & 3;
        let valid = if bit_op == 0 {
            is_data_ea(mode, reg)
        } else {
            is_data_alterable_ea(mode, reg)
        };
        return if valid {
            OpKind::BitDynamic
        } else {
            OpKind::Unimplemented
        };
    }

    let sub = (op >> 9) & 7;
    if sub == 4 {
        let bit_op = (op >> 6) & 3;
        let valid = if bit_op == 0 {
            mode != 1 && (mode != 7 || reg <= 3)
        } else {
            is_data_alterable_ea(mode, reg)
        };
        return if valid {
            OpKind::BitStatic
        } else {
            OpKind::Unimplemented
        };
    }

    let sz = (op >> 6) & 3;
    if sz == 3 || !is_data_alterable_ea(mode, reg) {
        return OpKind::Unimplemented;
    }

    match sub {
        0 => OpKind::Ori,
        1 => OpKind::Andi,
        2 => OpKind::Subi,
        3 => OpKind::Addi,
        5 => OpKind::Eori,
        6 => OpKind::Cmpi,
        _ => OpKind::Unimplemented,
    }
}

fn classify_group4(op: u16, mode: u8, reg: u8) -> OpKind {
    match op {
        0x4AFC => return OpKind::Illegal,
        0x4E40..=0x4E4F => return OpKind::Trap,
        0x4E70 => return OpKind::Reset,
        0x4E71 => return OpKind::Nop,
        0x4E72 => return OpKind::Stop,
        0x4E73 => return OpKind::Rte,
        0x4E75 => return OpKind::Rts,
        0x4E76 => return OpKind::Trapv,
        0x4E77 => return OpKind::Rtr,
        0x4E50..=0x4E57 => return OpKind::Link,
        0x4E58..=0x4E5F => return OpKind::Unlk,
        0x4E60..=0x4E6F => return OpKind::MoveUsp,
        0x4840..=0x4847 => return OpKind::Swap,
        0x4880..=0x4887 | 0x48C0..=0x48C7 => return OpKind::Ext,
        _ => {}
    }

    if (op & 0xFFC0) == 0x4800 && is_data_alterable_ea(mode, reg) {
        return OpKind::Nbcd;
    }
    if (op & 0xFFC0) == 0x4AC0 && is_data_alterable_ea(mode, reg) {
        return OpKind::Tas;
    }
    if (op & 0xF1C0) == 0x4180 && is_data_ea(mode, reg) {
        return OpKind::Chk;
    }

    if (op & 0xFFC0) == 0x4E80 && is_control_ea(mode, reg) {
        return OpKind::Jsr;
    }
    if (op & 0xFFC0) == 0x4EC0 && is_control_ea(mode, reg) {
        return OpKind::Jmp;
    }
    if (op & 0xFFC0) == 0x4840 && is_control_ea(mode, reg) {
        return OpKind::Pea;
    }
    if (op & 0xF1C0) == 0x41C0 && is_control_ea(mode, reg) {
        return OpKind::Lea;
    }
    if (op & 0xFFC0) == 0x40C0 && is_data_alterable_ea(mode, reg) {
        return OpKind::MoveFromSr;
    }
    if (op & 0xFFC0) == 0x44C0 && is_data_ea(mode, reg) {
        return OpKind::MoveToCcr;
    }
    if (op & 0xFFC0) == 0x46C0 && is_data_ea(mode, reg) {
        return OpKind::MoveToSr;
    }

    // MOVEM reg-to-mem (0x4880..0x48FF) and mem-to-reg (0x4C80..0x4CFF)
    if (op & 0xFB80) == 0x4880 {
        let mem_to_reg = (op & 0x0400) != 0;
        let valid = if mem_to_reg {
            is_control_ea(mode, reg) || mode == 3
        } else {
            (is_control_ea(mode, reg) && !(mode == 7 && reg >= 2)) || mode == 4
        };
        if valid {
            return OpKind::Movem;
        }
    }

    let sz = (op >> 6) & 3;
    if sz < 3 && is_data_alterable_ea(mode, reg) {
        match (op >> 8) & 0xF {
            0x0 => return OpKind::Negx,
            0x2 => return OpKind::Clr,
            0x4 => return OpKind::Neg,
            0x6 => return OpKind::Not,
            0xA => return OpKind::Tst,
            _ => {}
        }
    }

    OpKind::Unimplemented
}

fn classify_add_sub(op: u16, mode: u8, reg: u8, is_add: bool) -> OpKind {
    let opmode = (op >> 6) & 7;
    match opmode {
        3 | 7 if is_valid_any_ea(mode, reg) => {
            if is_add {
                OpKind::Adda
            } else {
                OpKind::Suba
            }
        }
        0 if is_data_ea(mode, reg) => {
            if is_add {
                OpKind::Add
            } else {
                OpKind::Sub
            }
        }
        1 | 2 if is_valid_any_ea(mode, reg) => {
            if is_add {
                OpKind::Add
            } else {
                OpKind::Sub
            }
        }
        4..=6 if mode == 0 || mode == 1 => {
            if is_add {
                OpKind::Addx
            } else {
                OpKind::Subx
            }
        }
        4..=6 if is_mem_alterable_ea(mode, reg) => {
            if is_add {
                OpKind::Add
            } else {
                OpKind::Sub
            }
        }
        _ => OpKind::Unimplemented,
    }
}
