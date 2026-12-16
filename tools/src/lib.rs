//! tinyscript のバイトコード道具一式（PC 側）
//!
//! - `opcodes`：opcode 表（`vm/include/ts_opcodes.h` から生成）
//! - `module`：`.tsb` の読み書き
//! - `decode` / `stack`：命令のデコード、max_stack の計算（検証器と同じ規則）
//! - `asm` / `disasm`：アセンブラと逆アセンブラ

pub mod asm;
pub mod decode;
pub mod disasm;
pub mod module;
pub mod opcodes;
pub mod stack;
