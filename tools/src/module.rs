//! `.ppb` モジュール形式（spec/bytecode.md §6）の読み書き

pub const MAGIC: &[u8; 4] = b"PPB0";
pub const HEADER_SIZE: usize = 32;
/// ネイティブ表・エクスポート表の 1 エントリ
pub const ENTRY_SIZE: usize = 8;
/// グローバルのエクスポート表の 1 エントリ
pub const GEXP_SIZE: usize = 12;
/// 関数表の 1 エントリ
pub const FUNC_SIZE: usize = 12;
/// ヘッダ flags bit0：f32 命令を使う
pub const FLAG_F32: u16 = 0x0001;
/// モジュール形式の版（spec/bytecode.md §6。VM は この版だけを受け付ける）
pub const VERSION: u16 = 3;

/// FNV-1a 32bit（offset basis 2166136261、prime 16777619）
/// 型コード（spec/bytecode.md §6 の sig）
pub mod tcode {
    pub const VOID: u8 = 0;
    pub const BOOL: u8 = 1;
    pub const I8: u8 = 2;
    pub const U8: u8 = 3;
    pub const I16: u8 = 4;
    pub const U16: u8 = 5;
    pub const I32: u8 = 6;
    pub const U32: u8 = 7;
    pub const F32: u8 = 8;
    // 9 は P11 までの str（ROM の文字列の ref 1 セル）。P12 で str は &[u8]（0x43）になった
}

/// 型シグネチャ：codes[0] が戻り値の型コード、残りが引数の型コード。0 にはならない。
pub fn sig(codes: &[u8]) -> u16 {
    let mut h: u32 = 2166136261;
    for &c in codes {
        h ^= c as u32;
        h = h.wrapping_mul(16777619);
    }
    match ((h >> 16) ^ (h & 0xFFFF)) as u16 {
        0 => 1,
        s => s,
    }
}

pub fn fnv1a(s: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Native {
    /// 型シグネチャ（spec/bytecode.md §6）。0 は照合しない。
    pub sig: u16,
    pub name_hash: u32,
    pub n_args: u8,
    pub n_ret: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    pub name_hash: u32,
    pub func: u16,
}

/// グローバルのエクスポート（export var）
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GExport {
    pub name_hash: u32,
    pub off: u32,
    pub size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Func {
    pub code_off: u32,
    pub n_args: u8,
    pub n_locals: u8,
    pub max_stack: u8,
    pub n_ret: u8,
    /// フレーム領域のバイト数（ローカルの集約型。spec/bytecode.md §2）
    pub frame_size: u16,
    /// task の関数（関数表の reserved のビット 0。DESIGN.md §10.13 の 6）
    pub task: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub version: u16,
    pub flags: u16,
    pub globals_size: u32,
    pub natives: Vec<Native>,
    pub exports: Vec<Export>,
    pub gexports: Vec<GExport>,
    pub funcs: Vec<Func>,
    /// 定数プール。長さは 4 の倍数にすること（to_bytes は検査しない）
    pub rom: Vec<u8>,
    pub code: Vec<u8>,
}

impl Default for Module {
    fn default() -> Self {
        Module {
            version: VERSION,
            flags: 0,
            globals_size: 0,
            natives: Vec::new(),
            exports: Vec::new(),
            gexports: Vec::new(),
            funcs: Vec::new(),
            rom: Vec::new(),
            code: Vec::new(),
        }
    }
}

fn rd16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn rd32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

impl Module {
    /// モジュールのバイト列を作る。各数値は表の長さからそのまま書く（検証はしない）。
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&self.flags.to_le_bytes());
        out.extend_from_slice(&(self.funcs.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.natives.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.exports.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.gexports.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.globals_size.to_le_bytes());
        out.extend_from_slice(&(self.rom.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.code.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for n in &self.natives {
            out.extend_from_slice(&n.name_hash.to_le_bytes());
            out.push(n.n_args);
            out.push(n.n_ret);
            out.extend_from_slice(&n.sig.to_le_bytes());
        }
        for e in &self.exports {
            out.extend_from_slice(&e.name_hash.to_le_bytes());
            out.extend_from_slice(&e.func.to_le_bytes());
            out.extend_from_slice(&[0, 0]);
        }
        for g in &self.gexports {
            out.extend_from_slice(&g.name_hash.to_le_bytes());
            out.extend_from_slice(&g.off.to_le_bytes());
            out.extend_from_slice(&g.size.to_le_bytes());
        }
        for f in &self.funcs {
            out.extend_from_slice(&f.code_off.to_le_bytes());
            out.push(f.n_args);
            out.push(f.n_locals);
            out.push(f.max_stack);
            out.push(f.n_ret);
            out.extend_from_slice(&f.frame_size.to_le_bytes());
            out.extend_from_slice(&(f.task as u16).to_le_bytes());
        }
        out.extend_from_slice(&self.rom);
        out.extend_from_slice(&self.code);
        out
    }

    /// バイト列を表に分解する。セクションがはみ出す場合だけエラーにする（内容の検証はしない）。
    pub fn parse(b: &[u8]) -> Result<Module, String> {
        if b.len() < HEADER_SIZE {
            return Err(format!("module too short ({} bytes)", b.len()));
        }
        if &b[0..4] != MAGIC {
            return Err("bad magic".into());
        }
        let n_funcs = rd16(b, 8) as usize;
        let n_natives = rd16(b, 10) as usize;
        let n_exports = rd16(b, 12) as usize;
        let n_gexports = rd16(b, 14) as usize;
        let rom_size = rd32(b, 20) as usize;
        let code_size = rd32(b, 24) as usize;
        let mut m = Module { version: rd16(b, 4), flags: rd16(b, 6), globals_size: rd32(b, 16), ..Default::default() };
        let need = HEADER_SIZE
            + ENTRY_SIZE * (n_natives + n_exports)
            + GEXP_SIZE * n_gexports
            + FUNC_SIZE * n_funcs
            + rom_size
            + code_size;
        if need > b.len() {
            return Err(format!("sections end at {need}, beyond module size {}", b.len()));
        }
        let mut o = HEADER_SIZE;
        for _ in 0..n_natives {
            m.natives.push(Native { name_hash: rd32(b, o), n_args: b[o + 4], n_ret: b[o + 5], sig: rd16(b, o + 6) });
            o += ENTRY_SIZE;
        }
        for _ in 0..n_exports {
            m.exports.push(Export { name_hash: rd32(b, o), func: rd16(b, o + 4) });
            o += ENTRY_SIZE;
        }
        for _ in 0..n_gexports {
            m.gexports.push(GExport { name_hash: rd32(b, o), off: rd32(b, o + 4), size: rd32(b, o + 8) });
            o += GEXP_SIZE;
        }
        for _ in 0..n_funcs {
            m.funcs.push(Func {
                code_off: rd32(b, o),
                n_args: b[o + 4],
                n_locals: b[o + 5],
                max_stack: b[o + 6],
                n_ret: b[o + 7],
                frame_size: rd16(b, o + 8),
                task: rd16(b, o + 10) & 1 != 0,
            });
            o += FUNC_SIZE;
        }
        m.rom = b[o..o + rom_size].to_vec();
        o += rom_size;
        m.code = b[o..o + code_size].to_vec();
        Ok(m)
    }

    /// 関数 i のコード範囲（spec §6 手順5：code_off が次に大きい関数の手前まで）
    pub fn func_range(&self, i: usize) -> (usize, usize) {
        let start = self.funcs[i].code_off as usize;
        let end =
            self.funcs.iter().map(|f| f.code_off as usize).filter(|&o| o > start).min().unwrap_or(self.code.len());
        (start, end.min(self.code.len()))
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn sig_known_values() {
        // tests/unit/test_api.c と tests/vm/native_sig.ppsa の値と同じ
        assert_eq!(sig(&[tcode::VOID, tcode::I32]), 0x852d);
        assert_eq!(sig(&[tcode::I32, tcode::I32, tcode::I32]), 0xc283);
        assert_eq!(sig(&[tcode::VOID, tcode::BOOL]), 0x864c);
    }

    use super::*;

    #[test]
    fn fnv1a_vectors() {
        assert_eq!(fnv1a(""), 0x811C9DC5);
        assert_eq!(fnv1a("a"), 0xE40C292C);
        assert_eq!(fnv1a("foobar"), 0xBF9CF968);
    }

    #[test]
    fn roundtrip() {
        let m = Module {
            flags: 1,
            globals_size: 8,
            natives: vec![Native { name_hash: 1, n_args: 2, n_ret: 1, sig: 0x1234 }],
            exports: vec![Export { name_hash: 7, func: 0 }],
            gexports: vec![GExport { name_hash: 9, off: 0x12345, size: 0x10004 }],
            funcs: vec![Func {
                code_off: 0,
                n_args: 0,
                n_locals: 1,
                max_stack: 2,
                n_ret: 0,
                frame_size: 0x1234,
                task: false,
            }],
            rom: vec![1, 0, b'x', 0],
            code: vec![0x4A],
            ..Default::default()
        };
        let b = m.to_bytes();
        assert_eq!(b.len(), HEADER_SIZE + 2 * ENTRY_SIZE + GEXP_SIZE + FUNC_SIZE + 4 + 1);
        assert_eq!(Module::parse(&b).unwrap(), m);
    }
}
