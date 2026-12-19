//! Two-pass assembler for the GC/Wii DSP instruction subset used by ANSND.
//!
//! This is a build tool, not a runtime dependency. Word addresses are resolved
//! before encoding and the resulting big-endian image is padded for DMA.
use std::collections::BTreeMap;

type Symbols<'a> = BTreeMap<&'a str, u16>;
type Error = &'static str;

#[derive(Clone, Copy)]
enum Kind {
    Reg(u16, u16),
    Indirect(u16),
    Imm(u16),
    Mem(u16),
    Target,
    OtherAcc,
}

#[derive(Clone, Copy)]
struct Field(Kind, u8, u16);

struct Op(u16, &'static [Field]);

use Kind::*;
const R: Kind = Reg(0, 31);
const AR: Kind = Reg(0, 3);
const IX: Kind = Reg(4, 7);
const ACC: Kind = Reg(32, 33);
const ACX: Kind = Reg(34, 35);
const LM: Kind = Reg(28, 31);
const M: Kind = Reg(30, 31);
const XL: Kind = Reg(24, 25);
const XH: Kind = Reg(26, 27);
const X: Kind = Reg(24, 27);
const XM: Kind = Reg(24, 31);
const P: Kind = Indirect(3);
const B: Kind = Imm(255);

// Operand fragments: register index or literal, starting bit, unshifted mask.
// A full-width zero-shift field is the second instruction word. Short-form
// DSP memory encodings accept sign-extended high addresses.
macro_rules! op {
    ($code:expr; $( $kind:expr => $shift:literal / $mask:literal ),* $(,)?) => {
        Op($code, &[$(Field($kind, $shift, $mask)),*])
    };
}

fn opcode(name: &str, parallel: bool) -> Result<Op, Error> {
    if parallel {
        return Ok(match name {
            "dr" => op!(0x04; AR => 0 / 3),
            "mv" => op!(0x10; X => 2 / 3, LM => 0 / 3),
            "s" => op!(0x20; P => 0 / 3, LM => 3 / 3),
            "l" => op!(0x40; XM => 3 / 7, P => 0 / 3),
            "ln" => op!(0x44; XM => 3 / 7, P => 0 / 3),
            "lsn" => op!(0x84; X => 4 / 3, M => 0 / 1),
            "ldax" => op!(0xc3; ACX => 4 / 1, Indirect(1) => 5 / 1),
            _ => return Err("unsupported parallel operation"),
        });
    }

    Ok(match name {
        "dar" => op!(0x0004; AR => 0 / 3),
        "iar" => op!(0x0008; AR => 0 / 3),
        "addarn" => op!(0x0010; AR => 0 / 3, IX => 2 / 3),
        "halt" => op!(0x0021;),
        "loop" => op!(0x0040; R => 0 / 31),
        "bloop" => op!(0x0060; R => 0 / 31, Target => 0 / 65535),
        "lri" => op!(0x0080; R => 0 / 31, Imm(65535) => 0 / 65535),
        "lr" => op!(0x00c0; R => 0 / 31, Mem(65535) => 0 / 65535),
        "sr" => op!(0x00e0; Mem(65535) => 0 / 65535, R => 0 / 31),
        "addi" => op!(0x0200; M => 8 / 1, Imm(65535) => 0 / 65535),
        "xori" => op!(0x0220; M => 8 / 1, Imm(65535) => 0 / 65535),
        "andi" => op!(0x0240; M => 8 / 1, Imm(65535) => 0 / 65535),
        "ori" => op!(0x0260; M => 8 / 1, Imm(65535) => 0 / 65535),
        "cmpi" => op!(0x0280; M => 8 / 1, Imm(65535) => 0 / 65535),
        "jge" => op!(0x0290; Target => 0 / 65535),
        "jne" => op!(0x0294; Target => 0 / 65535),
        "jeq" => op!(0x0295; Target => 0 / 65535),
        "jlnz" => op!(0x029c; Target => 0 / 65535),
        "jlz" => op!(0x029d; Target => 0 / 65535),
        "jmp" => op!(0x029f; Target => 0 / 65535),
        "andf" => op!(0x02a0; M => 8 / 1, Imm(65535) => 0 / 65535),
        "call" => op!(0x02bf; Target => 0 / 65535),
        "andcf" => op!(0x02c0; M => 8 / 1, Imm(65535) => 0 / 65535),
        "retge" => op!(0x02d0;),
        "ret" => op!(0x02df;),
        "rti" => op!(0x02ff;),
        "addis" => op!(0x0400; M => 8 / 1, B => 0 / 255),
        "cmpis" => op!(0x0600; M => 8 / 1, B => 0 / 255),
        "lris" => op!(0x0800; XM => 8 / 7, B => 0 / 255),
        "bloopi" => op!(0x1100; B => 0 / 255, Target => 0 / 65535),
        "sbset" => op!(0x1300; Imm(7) => 0 / 7),
        "lsl" => op!(0x1400; ACC => 8 / 1, Imm(63) => 0 / 63),
        "si" => op!(0x1600; Mem(255) => 0 / 255, Imm(65535) => 0 / 65535),
        "jmpr" => op!(0x170f; Reg(0, 7) => 5 / 7),
        "lrr" => op!(0x1800; R => 0 / 31, P => 5 / 3),
        "lrrd" => op!(0x1880; R => 0 / 31, P => 5 / 3),
        "lrri" => op!(0x1900; R => 0 / 31, P => 5 / 3),
        "srr" => op!(0x1a00; P => 5 / 3, R => 0 / 31),
        "srri" => op!(0x1b00; P => 5 / 3, R => 0 / 31),
        "mrr" => op!(0x1c00; R => 5 / 31, R => 0 / 31),
        "lrs" => op!(0x2000; XM => 8 / 7, Mem(255) => 0 / 255),
        "srs" => op!(0x2c00; Mem(255) => 0 / 255, LM => 8 / 3),
        "not" => op!(0x3280; M => 8 / 1),
        "orr" => op!(0x3800; M => 8 / 1, XH => 9 / 1),
        "addr" => op!(0x4000; M => 8 / 1, X => 9 / 3),
        "addax" => op!(0x4800; ACC => 8 / 1, ACX => 9 / 1),
        "addp" => op!(0x4e00; ACC => 8 / 1),
        "subr" => op!(0x5000; M => 8 / 1, X => 9 / 3),
        "sub" => op!(0x5c00; ACC => 8 / 1, OtherAcc => 0 / 0),
        "subp" => op!(0x5e00; ACC => 8 / 1),
        "movp" => op!(0x6e00; ACC => 8 / 1),
        "incm" => op!(0x7400; M => 8 / 1),
        "clr" => op!(0x8100; ACC => 11 / 1),
        "clrp" => op!(0x8400;),
        "tstaxh" => op!(0x8600; XH => 8 / 1),
        "m2" => op!(0x8a00;),
        "clr15" => op!(0x8c00;),
        "s40" => op!(0x8f00;),
        "mul" => op!(0x9000; XL => 11 / 1, XH => 11 / 1),
        "mulac" => op!(0x9400; XL => 11 / 1, XH => 11 / 1, ACC => 8 / 1),
        "mulmv" => op!(0x9600; XL => 11 / 1, XH => 11 / 1, ACC => 8 / 1),
        "tst" => op!(0xb100; ACC => 11 / 1),
        "mulc" => op!(0xc000; M => 12 / 1, XH => 11 / 1),
        "mulcac" => op!(0xc400; M => 12 / 1, XH => 11 / 1, ACC => 8 / 1),
        _ => return Err("unsupported DSP instruction"),
    })
}

fn reg(name: &str) -> Result<u16, Error> {
    let name = name.strip_prefix('$').ok_or("expected DSP register")?;
    let fixed = match name {
        "config" => Some(18),
        "status" => Some(19),
        "prod.l" => Some(20),
        "prod.m1" => Some(21),
        "prod.h" => Some(22),
        "prod.m2" => Some(23),
        _ => None,
    };
    if let Some(n) = fixed {
        return Ok(n);
    }
    for (prefix, suffix, first, count) in [
        ("ar", "", 0, 4),
        ("ix", "", 4, 4),
        ("wr", "", 8, 4),
        ("st", "", 12, 4),
        ("acc", ".h", 16, 2),
        ("acx", ".l", 24, 2),
        ("acx", ".h", 26, 2),
        ("acc", ".l", 28, 2),
        ("acc", ".m", 30, 2),
        ("acc", "", 32, 2),
        ("acx", "", 34, 2),
    ] {
        if let Some(i) = name
            .strip_prefix(prefix)
            .and_then(|x| x.strip_suffix(suffix))
            && let Ok(n) = i.parse::<u16>()
            && i.len() == 1
            && n < count
        {
            return Ok(first + n);
        }
    }
    Err("unknown DSP register")
}

fn evaluate(text: &str, symbols: &Symbols<'_>) -> Result<u16, Error> {
    struct Parser<'a, 'b> {
        tail: &'a str,
        symbols: &'b Symbols<'b>,
    }
    impl Parser<'_, '_> {
        fn expr(&mut self, precedence: u8) -> Result<u16, Error> {
            self.tail = self.tail.trim_start();
            let mut value = if let Some(tail) = self.tail.strip_prefix('(') {
                self.tail = tail;
                let value = self.expr(0)?;
                self.tail = self
                    .tail
                    .strip_prefix(')')
                    .ok_or("missing closing parenthesis")?;
                value
            } else {
                let end = self
                    .tail
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .unwrap_or(self.tail.len());
                let (token, next) = self.tail.split_at(end);
                self.tail = next;
                if let Some(hex) = token
                    .strip_prefix("0x")
                    .or_else(|| token.strip_prefix("0X"))
                {
                    u16::from_str_radix(hex, 16).map_err(|_| "invalid hexadecimal word")?
                } else if token.starts_with(|c: char| c.is_ascii_digit()) {
                    token.parse::<u16>().map_err(|_| "invalid decimal word")?
                } else {
                    *self.symbols.get(token).ok_or("undefined DSP symbol")?
                }
            };
            loop {
                self.tail = self.tail.trim_start();
                let Some(ch) = self.tail.as_bytes().first().copied() else {
                    break;
                };
                let p = match ch {
                    b'|' => 1,
                    b'+' => 2,
                    b'*' | b'/' => 3,
                    _ => break,
                };
                if p <= precedence {
                    break;
                }
                self.tail = &self.tail[1..];
                let right = self.expr(p)?;
                value = match ch {
                    b'|' => Some(value | right),
                    b'+' => value.checked_add(right),
                    b'*' => value.checked_mul(right),
                    b'/' => value.checked_div(right),
                    _ => unreachable!(),
                }
                .ok_or("overflow or division by zero in DSP expression")?;
            }
            Ok(value)
        }
    }
    let mut parser = Parser {
        tail: text,
        symbols,
    };
    let result = parser.expr(0)?;
    if !parser.tail.is_empty() {
        return Err("invalid DSP expression");
    }
    Ok(result)
}

impl Field {
    fn read(self, operand: &str, symbols: &Symbols<'_>) -> Result<u16, Error> {
        let Field(kind, _, _) = self;
        match kind {
            Reg(first, last) => {
                let value = reg(operand)?;
                if !(first..=last).contains(&value) {
                    return Err("wrong DSP register class");
                }
                Ok(value - first)
            }
            OtherAcc => Field(ACC, 0, 1).read(operand, symbols),
            Indirect(max) => Field(Reg(0, max), 0, max).read(
                operand
                    .strip_prefix('@')
                    .ok_or("expected indirect address register")?,
                symbols,
            ),
            Target => evaluate(operand, symbols),
            Imm(max) => {
                let value = evaluate(
                    operand
                        .strip_prefix('#')
                        .ok_or("expected immediate DSP operand")?,
                    symbols,
                )?;
                if value > max {
                    return Err("DSP immediate out of range");
                }
                Ok(value)
            }
            Mem(max) => {
                let value = evaluate(
                    operand
                        .strip_prefix('@')
                        .ok_or("expected DSP memory address")?,
                    symbols,
                )?;
                if max == 255 && !(value < 128 || value >= 0xff80) {
                    return Err("DSP short address out of range");
                }
                Ok(value & max)
            }
        }
    }
}

struct Instruction<'a> {
    name: &'a str,
    ext: Option<&'a str>,
    operands: &'a str,
    ext_operands: &'a str,
    op: Op,
}

impl<'a> Instruction<'a> {
    fn parse(text: &'a str) -> Result<Self, Error> {
        let split = text.find(char::is_whitespace).unwrap_or(text.len());
        let (mnemonic, args) = text.split_at(split);
        let (name, ext) = mnemonic
            .split_once('\'')
            .map_or((mnemonic, None), |(name, ext)| (name, Some(ext)));
        let (operands, ext_operands) = match (ext, args.split_once(':')) {
            (None, None) => (args, ""),
            (Some(_), Some(parts)) => parts,
            _ => return Err("parallel operation and operands must appear together"),
        };
        Ok(Self {
            name,
            ext,
            operands: operands.trim(),
            ext_operands: ext_operands.trim(),
            op: opcode(name, false)?,
        })
    }

    fn words(&self) -> usize {
        1 + usize::from(self.op.1.iter().any(|Field(_, _, mask)| *mask == u16::MAX))
    }

    fn encode(&self, symbols: &Symbols<'_>) -> Result<[u16; 2], Error> {
        let mut words = [self.op.0, 0];
        let mut occupied = self.op.0;
        Self::fields(
            &self.op,
            self.name,
            self.operands,
            symbols,
            &mut words,
            &mut occupied,
        )?;
        if let Some(ext) = self.ext {
            if self.op.0 < 0x3000 || self.words() != 1 {
                return Err("DSP instruction has no parallel field");
            }
            let op = opcode(ext, true)?;
            let bits =
                op.1.iter()
                    .fold(op.0, |bits, Field(_, shift, mask)| bits | (mask << shift));
            let limit = if self.op.0 < 0x4000 { 0x7f } else { 0xff };
            if bits & !limit != 0 || occupied & bits != 0 {
                return Err("parallel operation does not fit DSP instruction");
            }
            words[0] |= op.0;
            Self::fields(
                &op,
                ext,
                self.ext_operands,
                symbols,
                &mut words,
                &mut occupied,
            )?;
        }
        Ok(words)
    }

    fn fields(
        op: &Op,
        name: &str,
        text: &str,
        symbols: &Symbols<'_>,
        words: &mut [u16; 2],
        occupied: &mut u16,
    ) -> Result<(), Error> {
        let mut operands = text.split(',').filter(|_| !text.is_empty());
        let mut first = None;
        for (i, &field @ Field(kind, shift, mask)) in op.1.iter().enumerate() {
            let value = field.read(
                operands.next().ok_or("missing DSP operand")?.trim(),
                symbols,
            )?;
            if i == 0 {
                first = Some(value);
            } else if matches!(kind, OtherAcc) {
                if first == Some(value) {
                    return Err("expected opposite accumulator");
                }
                continue;
            } else if i == 1 && matches!(name, "mul" | "mulac" | "mulmv") && first != Some(value) {
                return Err("multiply needs low and high halves of the same ACX");
            }
            if mask == u16::MAX {
                words[1] = value;
            } else {
                debug_assert_eq!(value & !mask, 0);
                *occupied |= mask << shift;
                words[0] |= value << shift;
            }
        }
        if operands.next().is_some() {
            return Err("too many DSP operands");
        }
        Ok(())
    }
}

pub fn assemble(source: &str) -> Result<Vec<u8>, String> {
    let mut symbols = Symbols::new();
    let mut instructions = Vec::new();
    let mut words = 0u16;
    for (i, raw) in source.lines().enumerate() {
        let line = i + 1;
        let diagnostic = |e| format!("{line}: {e}");
        let mut text = raw
            .split_once("//")
            .map_or(raw, |(before, _)| before)
            .trim();
        if let Some((left, right)) = text.split_once(':')
            && !left.contains(char::is_whitespace)
        {
            if left.is_empty() || !left.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                return Err(diagnostic("invalid DSP label"));
            }
            text = right.trim();
            let value = if let Some(value) = text.strip_prefix("equ ") {
                text = "";
                evaluate(value, &symbols).map_err(diagnostic)?
            } else {
                words
            };
            if symbols.insert(left, value).is_some() {
                return Err(diagnostic("duplicate DSP symbol"));
            }
        }
        if text.is_empty() {
            continue;
        }
        let instruction = Instruction::parse(text).map_err(diagnostic)?;
        words = words
            .checked_add(instruction.words() as u16)
            .ok_or_else(|| diagnostic("DSP code too large"))?;
        instructions.push((line, instruction));
    }
    if !(1..=4096).contains(&words) {
        return Err("empty DSP image or larger than 8 KiB".into());
    }
    let padded = (usize::from(words) * 2).next_multiple_of(32);
    let mut output = Vec::with_capacity(padded);
    for (line, instruction) in instructions {
        let encoded = instruction
            .encode(&symbols)
            .map_err(|e| format!("{line}: {e}"))?;
        for word in &encoded[..instruction.words()] {
            output.extend_from_slice(&word.to_be_bytes());
        }
    }
    output.resize(padded, 0);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::assemble;

    #[test]
    fn forward_target_and_parallel_encoding() {
        let output = assemble("n: equ 1 + (2 * 3)\njmp target\nlri $ix1, #n\nclr'l $acc1 : $acc0.m, @$ar3\ntarget: halt").unwrap();
        assert_eq!(
            &output[..12],
            &[0x02, 0x9f, 0, 5, 0, 0x85, 0, 7, 0x89, 0x73, 0, 0x21]
        );
        assert_eq!(output.len(), 32);
        assert!(output[12..].iter().all(|&b| b == 0));
    }

    #[test]
    fn rejects_unknown_and_unrepresentable_operands() {
        for text in [
            "jmp missing",
            "halt #0",
            "lri $config, #0x10000",
            "lri $junk, #0",
            "n: equ 3/0\nhalt",
            "n: halt\nn: halt",
            "lrs $acc0.m, @127+1",
            "ret'l : $acc0.m, @$ar0",
            "clr'l $acc1",
            "sub $acc0, $acc0",
            "mul $acx0.l, $acx1.h",
            "not'ldax $acc0.m : $acx1, @$ar0",
        ] {
            assert!(assemble(text).is_err(), "{text}");
        }
    }
}
