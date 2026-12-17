//! pico-pico-script のバイトコード道具一式（PC 側）
//!
//! - `opcodes`：opcode 表（`vm/include/pps_opcodes.h` から生成）
//! - `module`：`.ppb` の読み書き
//! - `decode` / `stack`：命令のデコード、max_stack の計算（検証器と同じ規則）
//! - `asm` / `disasm`：アセンブラと逆アセンブラ
//! - `debug`：デバッグ情報 `.ppd`（spec/debug.md）

pub mod asm;
pub mod cli;
pub mod debug;
pub mod decode;
pub mod disasm;
pub mod module;
pub mod opcodes;
pub mod stack;
