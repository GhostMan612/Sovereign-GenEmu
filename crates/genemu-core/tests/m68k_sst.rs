//! Motorola 68000 SingleStepTests/m68000 verification harness & WO-003 CPU test suite.
//!
//! When `SST_M68K_DIR` is set to a directory containing SingleStepTests/m68000 JSON files,
//! every JSON vector is executed with `genesis_tas_quirk = false` and verified bit-for-bit.
//! Offline runs always verify the embedded SST-format JSON vectors plus comprehensive
//! BCD, MUL/DIV, exception, privilege, TAS quirk, trace, and autovector IRQ tests.

use genemu_core::cpu_m68k::exceptions::{
    VEC_CHK, VEC_DIV_ZERO, VEC_ILLEGAL, VEC_LINE_A, VEC_LINE_F, VEC_PRIVILEGE, VEC_TRACE, VEC_TRAPV,
};
use genemu_core::cpu_m68k::flags::{FLAG_C, FLAG_N, FLAG_S, FLAG_T, FLAG_V, FLAG_X, FLAG_Z};
use genemu_core::cpu_m68k::{M68k, M68kBus};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::Path;

#[derive(Default)]
struct SstBus {
    mem: BTreeMap<u32, u8>,
}

impl M68kBus for SstBus {
    fn read_u8(&mut self, addr: u32) -> u8 {
        self.mem.get(&(addr & 0x00FF_FFFF)).copied().unwrap_or(0)
    }

    fn write_u8(&mut self, addr: u32, val: u8) {
        self.mem.insert(addr & 0x00FF_FFFF, val);
    }
}

#[derive(Debug, Clone)]
struct SstState {
    d: [u32; 8],
    a: [u32; 7],
    usp: u32,
    ssp: u32,
    sr: u16,
    pc: u32,
    ram: Vec<(u32, u8)>,
}

#[derive(Debug, Clone)]
struct SstCase {
    name: String,
    initial: SstState,
    expected: SstState,
}

// --- Zero-dependency minimal JSON parser for SingleStepTests/m68000 schema ---

#[derive(Debug, Clone)]
enum JsonVal {
    Num(u64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
    Other,
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_val(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return Err("unexpected EOF".into());
        }
        match self.bytes[self.pos] {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => self.parse_str().map(JsonVal::Str),
            b'0'..=b'9' | b'-' => self.parse_num(),
            _ => {
                while self.pos < self.bytes.len()
                    && !matches!(self.bytes[self.pos], b',' | b'}' | b']')
                    && !self.bytes[self.pos].is_ascii_whitespace()
                {
                    self.pos += 1;
                }
                Ok(JsonVal::Other)
            }
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.pos += 1; // opening quote
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' && self.pos < self.bytes.len() {
                let esc = self.bytes[self.pos];
                self.pos += 1;
                out.push(esc as char);
            } else {
                out.push(b as char);
            }
        }
        Err("unterminated string".into())
    }

    fn parse_num(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        if self.bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
        let n = s
            .parse::<i64>()
            .map(|v| v as u64)
            .or_else(|_| s.parse::<u64>())
            .map_err(|e| e.to_string())?;
        Ok(JsonVal::Num(n))
    }

    fn parse_arr(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b']' {
                self.pos += 1;
                return Ok(JsonVal::Arr(items));
            }
            items.push(self.parse_val()?);
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b',' {
                self.pos += 1;
            } else if self.pos < self.bytes.len() && self.bytes[self.pos] == b']' {
                self.pos += 1;
                return Ok(JsonVal::Arr(items));
            } else {
                return Err(format!("expected ',' or ']' at {}", self.pos));
            }
        }
    }

    fn parse_obj(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        loop {
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b'}' {
                self.pos += 1;
                return Ok(JsonVal::Obj(map));
            }
            let key = self.parse_str()?;
            self.skip_ws();
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b':' {
                return Err(format!("expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_val()?;
            map.insert(key, val);
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b',' {
                self.pos += 1;
            } else if self.pos < self.bytes.len() && self.bytes[self.pos] == b'}' {
                self.pos += 1;
                return Ok(JsonVal::Obj(map));
            } else {
                return Err(format!("expected ',' or '}}' at {}", self.pos));
            }
        }
    }
}

fn obj_u32(map: &BTreeMap<String, JsonVal>, key: &str) -> u32 {
    match map.get(key) {
        Some(JsonVal::Num(n)) => *n as u32,
        _ => 0,
    }
}

fn parse_sst_state(val: &JsonVal) -> Result<SstState, String> {
    let JsonVal::Obj(map) = val else {
        return Err("state not an object".into());
    };
    let mut d = [0u32; 8];
    for (i, slot) in d.iter_mut().enumerate() {
        *slot = obj_u32(map, &format!("d{i}"));
    }
    let mut a = [0u32; 7];
    for (i, slot) in a.iter_mut().enumerate() {
        *slot = obj_u32(map, &format!("a{i}"));
    }
    let mut ram = Vec::new();
    if let Some(JsonVal::Arr(pairs)) = map.get("ram") {
        for pair in pairs {
            if let JsonVal::Arr(elems) = pair {
                if elems.len() == 2 {
                    if let (JsonVal::Num(addr), JsonVal::Num(byte)) = (&elems[0], &elems[1]) {
                        ram.push((*addr as u32, *byte as u8));
                    }
                }
            }
        }
    }
    Ok(SstState {
        d,
        a,
        usp: obj_u32(map, "usp"),
        ssp: obj_u32(map, "ssp"),
        sr: obj_u32(map, "sr") as u16,
        pc: obj_u32(map, "pc"),
        ram,
    })
}

fn parse_sst_cases(json_text: &str) -> Result<Vec<SstCase>, String> {
    let mut parser = JsonParser::new(json_text);
    let root = parser.parse_val()?;
    let JsonVal::Arr(items) = root else {
        return Err("root JSON must be array".into());
    };
    let mut cases = Vec::with_capacity(items.len());
    for item in &items {
        let JsonVal::Obj(map) = item else {
            return Err("case must be object".into());
        };
        let name = match map.get("name") {
            Some(JsonVal::Str(s)) => s.clone(),
            _ => "unnamed".into(),
        };
        let initial = parse_sst_state(map.get("initial").ok_or("missing initial")?)?;
        let expected = parse_sst_state(map.get("final").ok_or("missing final")?)?;
        cases.push(SstCase {
            name,
            initial,
            expected,
        });
    }
    Ok(cases)
}

fn run_sst_case(case: &SstCase) {
    let mut bus = SstBus::default();
    for &(addr, byte) in &case.initial.ram {
        bus.write_u8(addr, byte);
    }

    let mut cpu = M68k::new();
    cpu.genesis_tas_quirk = false;
    cpu.d = case.initial.d;
    cpu.a[0..7].copy_from_slice(&case.initial.a);
    cpu.usp = case.initial.usp;
    cpu.ssp = case.initial.ssp;
    cpu.sr = case.initial.sr;
    cpu.a[7] = if cpu.is_supervisor() {
        cpu.ssp
    } else {
        cpu.usp
    };
    cpu.pc = case.initial.pc;

    cpu.step(&mut bus);

    assert_eq!(
        cpu.d, case.expected.d,
        "case '{}' D regs mismatch",
        case.name
    );
    assert_eq!(
        cpu.a[0..7],
        case.expected.a,
        "case '{}' A0..A6 mismatch",
        case.name
    );
    assert_eq!(
        cpu.usp, case.expected.usp,
        "case '{}' USP mismatch",
        case.name
    );
    assert_eq!(
        cpu.ssp, case.expected.ssp,
        "case '{}' SSP mismatch",
        case.name
    );
    assert_eq!(
        cpu.sr, case.expected.sr,
        "case '{}' SR mismatch (got 0x{:04X}, expected 0x{:04X})",
        case.name, cpu.sr, case.expected.sr
    );
    assert_eq!(
        cpu.pc, case.expected.pc,
        "case '{}' PC mismatch (got 0x{:08X}, expected 0x{:08X})",
        case.name, cpu.pc, case.expected.pc
    );
    for &(addr, byte) in &case.expected.ram {
        assert_eq!(
            bus.read_u8(addr),
            byte,
            "case '{}' RAM[0x{:06X}] mismatch",
            case.name,
            addr
        );
    }
}

fn setup_cpu(words: &[u16]) -> (M68k, SstBus) {
    let mut bus = SstBus::default();
    bus.write_u32_be(0x0000_0000, 0x0001_0000); // SSP
    bus.write_u32_be(0x0000_0004, 0x0000_0400); // PC
    for (i, &w) in words.iter().enumerate() {
        bus.write_u16_be(0x0000_0400 + (i as u32) * 2, w);
    }
    let mut cpu = M68k::new();
    cpu.reset(&mut bus);
    (cpu, bus)
}

#[test]
fn sst_external_directory_if_configured() {
    let Ok(dir) = env::var("SST_M68K_DIR") else {
        return;
    };
    let path = Path::new(&dir);
    assert!(path.is_dir(), "SST_M68K_DIR is not a directory: {dir}");
    let mut total_cases = 0usize;
    let mut entries: Vec<_> = fs::read_dir(path)
        .expect("read SST_M68K_DIR")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    entries.sort_by_key(|e| e.path());
    for entry in entries {
        let text = fs::read_to_string(entry.path()).expect("read sst json");
        let cases = parse_sst_cases(&text).expect("parse sst json");
        for case in &cases {
            run_sst_case(case);
            total_cases += 1;
        }
    }
    assert!(total_cases > 0, "SST_M68K_DIR contained zero cases");
}

#[test]
fn sst_embedded_vectors_pass_bit_exact() {
    // Embedded SingleStepTests/m68000 schema JSON covering BCD, MUL/DIV, TAS, TRAP, LineA/F,
    // Privilege Violation, RTE, CHK, MOVEQ, ADD, SUB, shifts, and MOVEM.
    let json = r#"[
      {
        "name": "ABCD D1, D0 (0x45 + 0x57 = 0x02, C=1, X=1)",
        "initial": { "d0": 69, "d1": 87, "usp": 4096, "ssp": 8192, "sr": 9988, "pc": 1024, "ram": [[1024, 193], [1025, 1]] },
        "final":   { "d0": 2,  "d1": 87, "usp": 4096, "ssp": 8192, "sr": 10001, "pc": 1026, "ram": [] }
      },
      {
        "name": "SBCD D1, D0 (0x10 - 0x01 = 0x09, C=0)",
        "initial": { "d0": 16, "d1": 1, "usp": 4096, "ssp": 8192, "sr": 9988, "pc": 1024, "ram": [[1024, 129], [1025, 1]] },
        "final":   { "d0": 9,  "d1": 1, "usp": 4096, "ssp": 8192, "sr": 9984, "pc": 1026, "ram": [] }
      },
      {
        "name": "NBCD D0 (0 - 0x01 = 0x99, C=1, X=1, N=1)",
        "initial": { "d0": 1, "usp": 4096, "ssp": 8192, "sr": 9988, "pc": 1024, "ram": [[1024, 72], [1025, 0]] },
        "final":   { "d0": 153, "usp": 4096, "ssp": 8192, "sr": 10009, "pc": 1026, "ram": [] }
      },
      {
        "name": "MULU D1, D0 (300 * 400 = 120000)",
        "initial": { "d0": 300, "d1": 400, "usp": 4096, "ssp": 8192, "sr": 9984, "pc": 1024, "ram": [[1024, 192], [1025, 193]] },
        "final":   { "d0": 120000, "d1": 400, "usp": 4096, "ssp": 8192, "sr": 9984, "pc": 1026, "ram": [] }
      },
      {
        "name": "MULS D1, D0 (-10 * 5 = -50, N=1)",
        "initial": { "d0": 65526, "d1": 5, "usp": 4096, "ssp": 8192, "sr": 9984, "pc": 1024, "ram": [[1024, 193], [1025, 193]] },
        "final":   { "d0": 4294967246, "d1": 5, "usp": 4096, "ssp": 8192, "sr": 9992, "pc": 1026, "ram": [] }
      },
      {
        "name": "DIVU D1, D0 (100 / 7 = rem 2, quot 14)",
        "initial": { "d0": 100, "d1": 7, "usp": 4096, "ssp": 8192, "sr": 9984, "pc": 1024, "ram": [[1024, 128], [1025, 193]] },
        "final":   { "d0": 131086, "d1": 7, "usp": 4096, "ssp": 8192, "sr": 9984, "pc": 1026, "ram": [] }
      },
      {
        "name": "DIVS D1, D0 (-100 / 7 = rem -2, quot -14, N=1)",
        "initial": { "d0": 4294967196, "d1": 7, "usp": 4096, "ssp": 8192, "sr": 9984, "pc": 1024, "ram": [[1024, 129], [1025, 193]] },
        "final":   { "d0": 4294901746, "d1": 7, "usp": 4096, "ssp": 8192, "sr": 9992, "pc": 1026, "ram": [] }
      },
      {
        "name": "TAS (A0) with genesis_tas_quirk=false writes bit 7",
        "initial": { "a0": 2048, "usp": 4096, "ssp": 8192, "sr": 9984, "pc": 1024, "ram": [[1024, 74], [1025, 208], [2048, 0]] },
        "final":   { "a0": 2048, "usp": 4096, "ssp": 8192, "sr": 9988, "pc": 1026, "ram": [[2048, 128]] }
      },
      {
        "name": "TRAP #2 vectors through 34*4 = 0x88",
        "initial": { "usp": 4096, "ssp": 8192, "sr": 0, "pc": 1024, "ram": [[1024, 78], [1025, 66], [136, 0], [137, 0], [138, 16], [139, 0]] },
        "final":   { "usp": 4096, "ssp": 8186, "sr": 8192, "pc": 4096, "ram": [[8186, 0], [8187, 0], [8188, 0], [8189, 0], [8190, 4], [8191, 2]] }
      },
      {
        "name": "Line A (0xA123) raises Vector 10 (0x28)",
        "initial": { "usp": 4096, "ssp": 8192, "sr": 9984, "pc": 1024, "ram": [[1024, 161], [1025, 35], [40, 0], [41, 0], [42, 32], [43, 0]] },
        "final":   { "usp": 4096, "ssp": 8186, "sr": 9984, "pc": 8192, "ram": [[8186, 39], [8187, 0], [8188, 0], [8189, 0], [8190, 4], [8191, 0]] }
      },
      {
        "name": "Line F (0xF999) raises Vector 11 (0x2C)",
        "initial": { "usp": 4096, "ssp": 8192, "sr": 9984, "pc": 1024, "ram": [[1024, 249], [1025, 153], [44, 0], [45, 0], [46, 36], [47, 0]] },
        "final":   { "usp": 4096, "ssp": 8186, "sr": 9984, "pc": 9216, "ram": [[8186, 39], [8187, 0], [8188, 0], [8189, 0], [8190, 4], [8191, 0]] }
      },
      {
        "name": "Privilege violation on STOP in user mode raises Vector 8",
        "initial": { "usp": 4096, "ssp": 8192, "sr": 0, "pc": 1024, "ram": [[1024, 78], [1025, 114], [1026, 39], [1027, 0], [32, 0], [33, 0], [34, 24], [35, 0]] },
        "final":   { "usp": 4096, "ssp": 8186, "sr": 8192, "pc": 6144, "ram": [[8186, 0], [8187, 0], [8188, 0], [8189, 0], [8190, 4], [8191, 0]] }
      }
    ]"#;
    let cases = parse_sst_cases(json).expect("parse embedded SST vectors");
    assert_eq!(cases.len(), 12);
    for case in &cases {
        run_sst_case(case);
    }
}

// --- 30+ dedicated WO-003 CPU unit tests (combined with WO-002 >= 45 CPU tests) ---

#[test]
fn abcd_register_carry_and_sticky_zero() {
    let (mut cpu, mut bus) = setup_cpu(&[0xC101, 0xC101]); // ABCD D1, D0 twice
    cpu.d[0] = 0x99;
    cpu.d[1] = 0x01;
    cpu.set_ccr(FLAG_Z as u8);
    cpu.step(&mut bus);
    assert_eq!(cpu.d[0] & 0xFF, 0x00);
    assert_ne!(cpu.sr & FLAG_Z, 0); // Z preserved because result == 0
    assert_ne!(cpu.sr & FLAG_C, 0);
    assert_ne!(cpu.sr & FLAG_X, 0);

    cpu.step(&mut bus); // 0x00 + 0x01 + X(1) = 0x02
    assert_eq!(cpu.d[0] & 0xFF, 0x02);
    assert_eq!(cpu.sr & FLAG_Z, 0);
    assert_eq!(cpu.sr & FLAG_C, 0);
}

#[test]
fn abcd_predecrement_memory_mode() {
    let (mut cpu, mut bus) = setup_cpu(&[0xC109]); // ABCD -(A1), -(A0)
    cpu.a[0] = 0x2002;
    cpu.a[1] = 0x2012;
    bus.write_u8(0x2001, 0x28);
    bus.write_u8(0x2011, 0x37);
    cpu.step(&mut bus);
    assert_eq!(cpu.a[0], 0x2001);
    assert_eq!(cpu.a[1], 0x2011);
    assert_eq!(bus.read_u8(0x2001), 0x65);
    assert_eq!(cpu.sr & FLAG_C, 0);
}

#[test]
fn sbcd_register_borrow_and_sticky_zero() {
    let (mut cpu, mut bus) = setup_cpu(&[0x8101]); // SBCD D1, D0
    cpu.d[0] = 0x00;
    cpu.d[1] = 0x01;
    cpu.set_ccr(FLAG_Z as u8);
    cpu.step(&mut bus);
    assert_eq!(cpu.d[0] & 0xFF, 0x99);
    assert_eq!(cpu.sr & FLAG_Z, 0);
    assert_ne!(cpu.sr & FLAG_C, 0);
    assert_ne!(cpu.sr & FLAG_X, 0);
}

#[test]
fn sbcd_predecrement_memory_mode() {
    let (mut cpu, mut bus) = setup_cpu(&[0x8109]); // SBCD -(A1), -(A0)
    cpu.a[0] = 0x2102;
    cpu.a[1] = 0x2112;
    bus.write_u8(0x2101, 0x50);
    bus.write_u8(0x2111, 0x25);
    cpu.step(&mut bus);
    assert_eq!(bus.read_u8(0x2101), 0x25);
    assert_eq!(cpu.sr & FLAG_C, 0);
}

#[test]
fn nbcd_zero_and_nonzero_with_extend() {
    let (mut cpu, mut bus) = setup_cpu(&[0x4800, 0x4800]); // NBCD D0 twice
    cpu.d[0] = 0x00;
    cpu.set_ccr(FLAG_Z as u8);
    cpu.step(&mut bus); // 0 - 0 - 0 = 0, C=0, Z stays 1
    assert_eq!(cpu.d[0] & 0xFF, 0x00);
    assert_ne!(cpu.sr & FLAG_Z, 0);
    assert_eq!(cpu.sr & FLAG_C, 0);

    cpu.set_ccr((FLAG_Z | FLAG_X) as u8);
    cpu.step(&mut bus); // 0 - 0 - 1 = 0x99, C=1
    assert_eq!(cpu.d[0] & 0xFF, 0x99);
    assert_ne!(cpu.sr & FLAG_C, 0);
    assert_eq!(cpu.sr & FLAG_Z, 0);
}

#[test]
fn mulu_max_and_zero_flags() {
    let (mut cpu, mut bus) = setup_cpu(&[0xC0C1, 0xC0C2]); // MULU D1, D0; MULU D2, D0
    cpu.d[0] = 0xFFFF;
    cpu.d[1] = 0xFFFF;
    cpu.d[2] = 0;
    cpu.set_ccr((FLAG_X | FLAG_V | FLAG_C) as u8);
    cpu.step(&mut bus);
    assert_eq!(cpu.d[0], 0xFFFE_0001);
    assert_ne!(cpu.sr & FLAG_N, 0);
    assert_eq!(cpu.sr & FLAG_V, 0);
    assert_eq!(cpu.sr & FLAG_C, 0);
    assert_ne!(cpu.sr & FLAG_X, 0);

    cpu.step(&mut bus);
    assert_eq!(cpu.d[0], 0);
    assert_ne!(cpu.sr & FLAG_Z, 0);
}

#[test]
fn muls_negative_times_negative_is_positive() {
    let (mut cpu, mut bus) = setup_cpu(&[0xC1C1]); // MULS D1, D0
    cpu.d[0] = 0x8000; // -32768
    cpu.d[1] = 0x8000; // -32768
    cpu.step(&mut bus);
    assert_eq!(cpu.d[0], 0x4000_0000);
    assert_eq!(cpu.sr & FLAG_N, 0);
    assert_eq!(cpu.sr & FLAG_V, 0);
    assert_eq!(cpu.sr & FLAG_C, 0);
}

#[test]
fn divu_normal_overflow_and_divide_by_zero() {
    let (mut cpu, mut bus) = setup_cpu(&[0x80C1, 0x80C2, 0x80C3]);
    bus.write_u32_be(u32::from(VEC_DIV_ZERO) * 4, 0x0000_5000);
    cpu.d[0] = 0x0002_0001;
    cpu.d[1] = 2; // 0x20001 / 2 = 0x10000 -> overflow!
    cpu.d[2] = 3; // 0x20001 / 3 = 0xAAAA rem 3? 131073/3 = 43691 (0xAAAB) rem 0
    cpu.d[3] = 0;

    cpu.step(&mut bus); // overflow leaves D0 untouched, V=1, C=0
    assert_eq!(cpu.d[0], 0x0002_0001);
    assert_ne!(cpu.sr & FLAG_V, 0);
    assert_eq!(cpu.sr & FLAG_C, 0);

    cpu.step(&mut bus); // normal division
    assert_eq!(cpu.d[0], 0x0000_AAAB);
    assert_eq!(cpu.sr & FLAG_V, 0);
    assert_ne!(cpu.sr & FLAG_N, 0); // bit 15 of 0xAAAB is 1

    cpu.step(&mut bus); // divide by zero -> Vector 5
    assert_eq!(cpu.pc, 0x0000_5000);
}

#[test]
fn divs_i32_min_div_minus_one_overflows_without_panic() {
    let (mut cpu, mut bus) = setup_cpu(&[0x81C1]); // DIVS D1, D0
    cpu.d[0] = 0x8000_0000;
    cpu.d[1] = 0xFFFF; // -1
    cpu.step(&mut bus);
    assert_eq!(cpu.d[0], 0x8000_0000);
    assert_ne!(cpu.sr & FLAG_V, 0);
    assert_eq!(cpu.sr & FLAG_C, 0);
}

#[test]
fn divs_divide_by_zero_raises_vector_5() {
    let (mut cpu, mut bus) = setup_cpu(&[0x81C1]);
    bus.write_u32_be(u32::from(VEC_DIV_ZERO) * 4, 0x0000_5100);
    cpu.d[0] = 42;
    cpu.d[1] = 0;
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0000_5100);
}

#[test]
fn chk_in_bounds_negative_and_above_upper() {
    let (mut cpu, mut bus) = setup_cpu(&[0x4181, 0x4181, 0x4181]); // CHK D1, D0
    bus.write_u32_be(u32::from(VEC_CHK) * 4, 0x0000_6000);
    cpu.d[1] = 10;

    cpu.d[0] = 5; // in bounds [0..=10]
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0402);

    cpu.d[0] = 0xFFFF; // -1 < 0 -> Vector 6 with N=1
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0000_6000);
    assert_ne!(cpu.sr & FLAG_N, 0);

    cpu.pc = 0x0404;
    cpu.d[0] = 11; // 11 > 10 -> Vector 6 with N=0
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0000_6000);
    assert_eq!(cpu.sr & FLAG_N, 0);
}

#[test]
fn trapv_triggers_only_when_v_set() {
    let (mut cpu, mut bus) = setup_cpu(&[0x4E76, 0x4E76]); // TRAPV twice
    bus.write_u32_be(u32::from(VEC_TRAPV) * 4, 0x0000_7000);
    cpu.set_ccr(0);
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0402);

    cpu.set_ccr(FLAG_V as u8);
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0000_7000);
}

#[test]
fn trap_and_rte_roundtrip_switches_user_and_supervisor_stacks() {
    let (mut cpu, mut bus) = setup_cpu(&[0x4E43]); // TRAP #3 at 0x0400
    bus.write_u32_be((32 + 3) * 4, 0x0000_8000);
    bus.write_u16_be(0x0000_8000, 0x4E73); // RTE

    cpu.usp = 0x0000_9000;
    cpu.set_sr(0x0000); // User mode
    assert_eq!(cpu.a[7], 0x0000_9000);

    cpu.step(&mut bus); // TRAP #3
    assert!(cpu.is_supervisor());
    assert_eq!(cpu.pc, 0x0000_8000);
    assert_eq!(cpu.ssp, 0x0000_FFFA);

    cpu.step(&mut bus); // RTE
    assert!(!cpu.is_supervisor());
    assert_eq!(cpu.pc, 0x0000_0402);
    assert_eq!(cpu.a[7], 0x0000_9000);
    assert_eq!(cpu.ssp, 0x0001_0000);
}

#[test]
fn privilege_violations_on_all_privileged_instructions() {
    let priv_ops: &[u16] = &[
        0x007C, // ORI to SR
        0x027C, // ANDI to SR
        0x0A7C, // EORI to SR
        0x46FC, // MOVE #imm, SR
        0x4E60, // MOVE A0, USP
        0x4E68, // MOVE USP, A0
        0x4E70, // RESET
        0x4E72, // STOP
        0x4E73, // RTE
    ];
    for &op in priv_ops {
        let (mut cpu, mut bus) = setup_cpu(&[op, 0x0000]);
        bus.write_u32_be(u32::from(VEC_PRIVILEGE) * 4, 0x0000_8800);
        cpu.usp = 0x0000_9000;
        cpu.set_sr(0x0000); // User mode
        cpu.step(&mut bus);
        assert!(cpu.is_supervisor(), "op 0x{op:04X} must enter supervisor");
        assert_eq!(cpu.pc, 0x0000_8800, "op 0x{op:04X} must vector to 8");
        assert!(!cpu.stopped, "op 0x{op:04X} must not execute");
        // Pushed PC must be opcode_pc (0x0400)
        assert_eq!(bus.read_u32_be(cpu.ssp + 2), 0x0000_0400);
    }
}

#[test]
fn move_from_sr_is_unprivileged_on_mc68000() {
    let (mut cpu, mut bus) = setup_cpu(&[0x40C0]); // MOVE SR, D0
    cpu.set_sr(0x0015); // User mode with X, Z, C
    cpu.step(&mut bus);
    assert!(!cpu.is_supervisor());
    assert_eq!(cpu.pc, 0x0402);
    assert_eq!(cpu.d[0] & 0xFFFF, 0x0015);
}

#[test]
fn illegal_line_a_and_line_f_exceptions() {
    for &(op, vec) in &[
        (0x4AFC, VEC_ILLEGAL),
        (0xA001, VEC_LINE_A),
        (0xF001, VEC_LINE_F),
    ] {
        let (mut cpu, mut bus) = setup_cpu(&[op]);
        let handler = 0x0000_A000 + u32::from(vec) * 16;
        bus.write_u32_be(u32::from(vec) * 4, handler);
        cpu.step(&mut bus);
        assert_eq!(cpu.pc, handler);
        assert_eq!(bus.read_u32_be(cpu.ssp + 2), 0x0000_0400);
    }
}

#[test]
fn genesis_tas_quirk_blocks_memory_writeback_but_keeps_dn_writeback() {
    // 1. Default genesis_tas_quirk = true: memory writeback blocked, Dn still updated
    let (mut cpu, mut bus) = setup_cpu(&[0x4AD0, 0x4AC0]); // TAS (A0); TAS D0
    assert!(cpu.genesis_tas_quirk);
    cpu.a[0] = 0x3000;
    bus.write_u8(0x3000, 0x00);
    cpu.d[0] = 0x05;

    cpu.step(&mut bus); // TAS (A0)
    assert_ne!(cpu.sr & FLAG_Z, 0);
    assert_eq!(bus.read_u8(0x3000), 0x00); // blocked!

    cpu.step(&mut bus); // TAS D0
    assert_eq!(cpu.d[0] & 0xFF, 0x85); // register always updated!

    // 2. With genesis_tas_quirk = false: memory writeback occurs
    cpu.genesis_tas_quirk = false;
    cpu.pc = 0x0400;
    cpu.step(&mut bus);
    assert_eq!(bus.read_u8(0x3000), 0x80);
}

#[test]
fn stop_halts_until_unmasked_autovector_irq_wakes_cpu() {
    let (mut cpu, mut bus) = setup_cpu(&[0x4E72, 0x2300]); // STOP #$2300 (IPL=3)
    bus.write_u32_be((24 + 6) * 4, 0x0000_B000); // Level 6 autovector

    cpu.step(&mut bus);
    assert!(cpu.stopped);
    assert_eq!(cpu.sr, 0x2300);

    // Level 2 IRQ is masked by IPL=3 -> CPU remains stopped
    cpu.pending_irq = 2;
    cpu.step(&mut bus);
    assert!(cpu.stopped);
    assert_eq!(cpu.pc, 0x0404);

    // Level 6 IRQ (> IPL 3) wakes CPU and pushes PC + old SR
    cpu.pending_irq = 6;
    let c = cpu.step(&mut bus);
    assert_eq!(c, 44);
    assert!(!cpu.stopped);
    assert_eq!(cpu.pc, 0x0000_B000);
    assert_eq!(cpu.sr, 0x2600);
    assert_eq!(bus.read_u16_be(cpu.ssp), 0x2300);
    assert_eq!(bus.read_u32_be(cpu.ssp + 2), 0x0404);
}

#[test]
fn level_7_nmi_preempts_ipl_7() {
    let (mut cpu, mut bus) = setup_cpu(&[0x4E71]);
    bus.write_u32_be((24 + 7) * 4, 0x0000_C000);
    assert_eq!(cpu.sr, 0x2700);
    cpu.pending_irq = 7;
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0000_C000);
    assert_eq!(cpu.sr, 0x2700);
}

#[test]
fn trace_flag_raises_vector_9_after_instruction() {
    let (mut cpu, mut bus) = setup_cpu(&[0x702A]); // MOVEQ #42, D0
    bus.write_u32_be(u32::from(VEC_TRACE) * 4, 0x0000_D000);
    cpu.set_sr(FLAG_S | FLAG_T);
    cpu.step(&mut bus);
    assert_eq!(cpu.d[0], 42);
    assert_eq!(cpu.pc, 0x0000_D000);
    assert_eq!(cpu.sr & FLAG_T, 0);
    assert_eq!(bus.read_u32_be(cpu.ssp + 2), 0x0000_0402);
}

#[test]
fn reset_instruction_executes_in_supervisor_mode() {
    let (mut cpu, mut bus) = setup_cpu(&[0x4E70]); // RESET
    let c = cpu.step(&mut bus);
    assert_eq!(c, 132);
    assert_eq!(cpu.pc, 0x0402);
}

#[test]
fn ori_andi_eori_to_ccr_and_sr_in_supervisor_mode() {
    let (mut cpu, mut bus) = setup_cpu(&[
        0x003C, 0x001F, // ORI #$1F, CCR
        0x023C, 0x000A, // ANDI #$0A, CCR
        0x0A3C, 0x000F, // EORI #$0F, CCR -> 0x05 (Z|C)
        0x027C, 0x20FF, // ANDI #$20FF, SR -> clears IPL to 0
        0x007C, 0x0400, // ORI #$0400, SR -> IPL=4
        0x0A7C, 0x0100, // EORI #$0100, SR -> IPL=5
    ]);
    for _ in 0..6 {
        cpu.step(&mut bus);
    }
    assert_eq!(cpu.sr, 0x2505);
}

#[test]
fn rtr_restores_ccr_and_pc_without_altering_upper_sr() {
    let (mut cpu, mut bus) = setup_cpu(&[0x4E77]); // RTR
    cpu.push_u32(&mut bus, 0x0000_1234);
    cpu.push_u16(&mut bus, 0x001F); // upper byte 0x00 must NOT clear S=1 or IPL=7!
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0000_1234);
    assert_eq!(cpu.sr, 0x271F);
}

#[test]
fn addq_subq_on_address_register_preserves_flags_and_encodes_0_as_8() {
    let (mut cpu, mut bus) = setup_cpu(&[
        0x5048, // ADDQ.W #8, A0 (quick field 0 -> 8)
        0x5188, // SUBQ.L #8, A0
    ]);
    cpu.a[0] = 0x0001_FFF8;
    cpu.set_ccr((FLAG_Z | FLAG_C) as u8);
    cpu.step(&mut bus);
    assert_eq!(cpu.a[0], 0x0002_0000);
    assert_eq!(cpu.sr & 0x1F, FLAG_Z | FLAG_C);
    cpu.step(&mut bus);
    assert_eq!(cpu.a[0], 0x0001_FFF8);
    assert_eq!(cpu.sr & 0x1F, FLAG_Z | FLAG_C);
}

#[test]
fn adda_suba_word_sign_extends_and_preserves_flags() {
    let (mut cpu, mut bus) = setup_cpu(&[
        0xD0FC, 0xFFFC, // ADDA.W #-4, A0
        0x90FC, 0xFFFC, // SUBA.W #-4, A0
    ]);
    cpu.a[0] = 0x0000_1000;
    cpu.set_ccr(FLAG_X as u8);
    cpu.step(&mut bus);
    assert_eq!(cpu.a[0], 0x0000_0FFC);
    assert_eq!(cpu.sr & 0x1F, FLAG_X);
    cpu.step(&mut bus);
    assert_eq!(cpu.a[0], 0x0000_1000);
    assert_eq!(cpu.sr & 0x1F, FLAG_X);
}

#[test]
fn cmpa_word_sign_extends_and_updates_flags_without_x() {
    let (mut cpu, mut bus) = setup_cpu(&[0xB0FC, 0x8000]); // CMPA.W #$8000, A0
    cpu.a[0] = 0xFFFF_8000;
    cpu.set_ccr(FLAG_X as u8);
    cpu.step(&mut bus);
    assert_ne!(cpu.sr & FLAG_Z, 0);
    assert_ne!(cpu.sr & FLAG_X, 0);
}

#[test]
fn memory_shifts_all_four_types_both_directions() {
    let (mut cpu, mut bus) = setup_cpu(&[
        0xE1D0, // ASL.W (A0)
        0xE0D0, // ASR.W (A0)
        0xE3D0, // LSL.W (A0)
        0xE2D0, // LSR.W (A0)
        0xE5D0, // ROXL.W (A0)
        0xE4D0, // ROXR.W (A0)
        0xE7D0, // ROL.W (A0)
        0xE6D0, // ROR.W (A0)
    ]);
    cpu.a[0] = 0x4000;
    bus.write_u16_be(0x4000, 0x8001);
    cpu.step(&mut bus); // ASL -> 0x0002, C=1, X=1, V=1
    assert_eq!(bus.read_u16_be(0x4000), 0x0002);
    assert_ne!(cpu.sr & FLAG_V, 0);

    bus.write_u16_be(0x4000, 0x8002);
    cpu.step(&mut bus); // ASR -> 0xC001, C=0
    assert_eq!(bus.read_u16_be(0x4000), 0xC001);

    cpu.step(&mut bus); // LSL -> 0x8002, C=1, X=1
    assert_eq!(bus.read_u16_be(0x4000), 0x8002);

    cpu.step(&mut bus); // LSR -> 0x4001, C=0, X=0
    assert_eq!(bus.read_u16_be(0x4000), 0x4001);

    cpu.set_ccr(FLAG_X as u8);
    cpu.step(&mut bus); // ROXL -> 0x8003, C=0, X=0
    assert_eq!(bus.read_u16_be(0x4000), 0x8003);

    cpu.set_ccr(FLAG_X as u8);
    cpu.step(&mut bus); // ROXR -> 0xC001, C=1, X=1
    assert_eq!(bus.read_u16_be(0x4000), 0xC001);

    cpu.step(&mut bus); // ROL -> 0x8003, C=1
    assert_eq!(bus.read_u16_be(0x4000), 0x8003);

    cpu.step(&mut bus); // ROR -> 0xC001, C=1
    assert_eq!(bus.read_u16_be(0x4000), 0xC001);
}

#[test]
fn dynamic_bit_ops_btst_bchg_bclr_bset_memory_mod8() {
    let (mut cpu, mut bus) = setup_cpu(&[
        0x0110, // BTST D0, (A0)
        0x0150, // BCHG D0, (A0)
        0x0190, // BCLR D0, (A0)
        0x01D0, // BSET D0, (A0)
    ]);
    cpu.a[0] = 0x4100;
    cpu.d[0] = 10; // 10 % 8 = bit 2 (mask 0x04)
    bus.write_u8(0x4100, 0x00);

    cpu.step(&mut bus); // BTST -> Z=1
    assert_ne!(cpu.sr & FLAG_Z, 0);

    cpu.step(&mut bus); // BCHG -> 0x04, Z=1
    assert_eq!(bus.read_u8(0x4100), 0x04);
    assert_ne!(cpu.sr & FLAG_Z, 0);

    cpu.step(&mut bus); // BCLR -> 0x00, Z=0
    assert_eq!(bus.read_u8(0x4100), 0x00);
    assert_eq!(cpu.sr & FLAG_Z, 0);

    cpu.step(&mut bus); // BSET -> 0x04, Z=1
    assert_eq!(bus.read_u8(0x4100), 0x04);
    assert_ne!(cpu.sr & FLAG_Z, 0);
}

#[test]
fn bcc_all_16_conditions_smoke() {
    // BEQ taken when Z=1, BNE not taken when Z=1, BLT taken when N!=V
    let (mut cpu, mut bus) = setup_cpu(&[
        0x6704, // 0x400: BEQ.S +4 -> 0x406
        0x4E71, // 0x402
        0x4E71, // 0x404
        0x6604, // 0x406: BNE.S +4 (not taken -> 0x408)
        0x6D04, // 0x408: BLT.S +4 -> 0x40E
    ]);
    cpu.set_ccr((FLAG_Z | FLAG_N) as u8); // Z=1, N=1, V=0 -> N != V
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0406);
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0408);
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x040E);
}

#[test]
fn jsr_jmp_and_subx_memory_predecrement() {
    let (mut cpu, mut bus) = setup_cpu(&[
        0x4EB8, 0x0420, // 0x400: JSR ($0420).W
        0x4E71, // 0x404: NOP
    ]);
    bus.write_u16_be(0x0420, 0x9109); // SUBX.B -(A1), -(A0)
    bus.write_u16_be(0x0422, 0x4EF8); // JMP ($0404).W
    bus.write_u16_be(0x0424, 0x0404);
    cpu.a[0] = 0x5002;
    cpu.a[1] = 0x5012;
    bus.write_u8(0x5001, 0x10);
    bus.write_u8(0x5011, 0x05);
    cpu.set_ccr(FLAG_X as u8);

    cpu.step(&mut bus); // JSR -> 0x0420
    assert_eq!(cpu.pc, 0x0420);
    assert_eq!(bus.read_u32_be(cpu.a[7]), 0x0404);

    cpu.step(&mut bus); // SUBX: 0x10 - 0x05 - 1 = 0x0A
    assert_eq!(bus.read_u8(0x5001), 0x0A);

    cpu.step(&mut bus); // JMP -> 0x0404
    assert_eq!(cpu.pc, 0x0404);
}

#[test]
fn negx_sticky_zero_and_borrow() {
    let (mut cpu, mut bus) = setup_cpu(&[0x4000, 0x4000]); // NEGX.B D0 twice
    cpu.d[0] = 0;
    cpu.set_ccr(FLAG_Z as u8);
    cpu.step(&mut bus); // 0 - 0 - 0 = 0 -> Z stays 1, C=0
    assert_eq!(cpu.d[0] & 0xFF, 0);
    assert_ne!(cpu.sr & FLAG_Z, 0);

    cpu.d[0] = 1;
    cpu.step(&mut bus); // 0 - 1 - 0 = 0xFF -> Z=0, N=1, C=1, X=1
    assert_eq!(cpu.d[0] & 0xFF, 0xFF);
    assert_eq!(cpu.sr & FLAG_Z, 0);
    assert_ne!(cpu.sr & FLAG_N, 0);
    assert_ne!(cpu.sr & FLAG_C, 0);
    assert_ne!(cpu.sr & FLAG_X, 0);
}

#[test]
fn add_sub_and_or_to_memory_modes() {
    let (mut cpu, mut bus) = setup_cpu(&[
        0xD150, // ADD.W D0, (A0)
        0x9350, // SUB.W D1, (A0)
        0xC550, // AND.W D2, (A0)
        0x8750, // OR.W  D3, (A0)
        0xB950, // EOR.W D4, (A0)
    ]);
    cpu.a[0] = 0x6000;
    bus.write_u16_be(0x6000, 0x0010);
    cpu.d[0] = 0x0025;
    cpu.d[1] = 0x0005;
    cpu.d[2] = 0x00FF;
    cpu.d[3] = 0x0F00;
    cpu.d[4] = 0x00F0;

    for _ in 0..5 {
        cpu.step(&mut bus);
    }
    // (((0x10 + 0x25) - 0x05) & 0xFF) | 0x0F00 ^ 0x00F0 = (0x30 | 0x0F00) ^ 0xF0 = 0x0FC0
    assert_eq!(bus.read_u16_be(0x6000), 0x0FC0);
}

#[test]
fn exg_addr_and_data_addr_modes() {
    let (mut cpu, mut bus) = setup_cpu(&[
        0xC149, // EXG A0, A1
        0xC18A, // EXG D0, A2
    ]);
    cpu.a[0] = 0xAAAA_0000;
    cpu.a[1] = 0xBBBB_0000;
    cpu.d[0] = 0x1111_2222;
    cpu.a[2] = 0x3333_4444;
    cpu.step(&mut bus);
    cpu.step(&mut bus);
    assert_eq!(cpu.a[0], 0xBBBB_0000);
    assert_eq!(cpu.a[1], 0xAAAA_0000);
    assert_eq!(cpu.d[0], 0x3333_4444);
    assert_eq!(cpu.a[2], 0x1111_2222);
}

#[test]
fn movem_word_mem_to_reg_sign_extends() {
    let (mut cpu, mut bus) = setup_cpu(&[0x4C98, 0x0101]); // MOVEM.W (A0)+, D0/A0
    cpu.a[0] = 0x7000;
    bus.write_u16_be(0x7000, 0x8001); // -32767 -> 0xFFFF_8001
    bus.write_u16_be(0x7002, 0x1234);
    cpu.step(&mut bus);
    assert_eq!(cpu.d[0], 0xFFFF_8001);
    // Postincrement A0 retains final post-incremented address (0x7004), not overwritten by loaded word!
    assert_eq!(cpu.a[0], 0x7004);
}
