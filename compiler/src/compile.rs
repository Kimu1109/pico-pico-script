//! 意味解析とコード生成（DESIGN.md §4・§5）
//!
//! トップレベルの名前を先に集め（前方参照のため）、構造体レイアウト・定数・関数の型・グローバルの配置を
//! 決めてから、関数ごとに「式を型付きの木（TE）にする → スタックコードを出す」を文単位で行う。

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use ppstools::module::{fnv1a, sig, Export, Func, GExport, Module, Native, FLAG_F32};
use ppstools::opcodes::{self, op};
use ppstools::stack;

use crate::ast::*;
use crate::diag::{err, push_diag, Diag, Pos, Res};
use crate::emit::Emitter;
use crate::generic::{const_arg, inst_name, instantiate, unify, Need};
use crate::types::{cell_value, fold_bin, fold_cast, int_subset, normalize, Ty};

pub struct Output {
    pub module: Module,
    /// 関数番号 → 名前（0 は `__init`）
    pub func_names: Vec<String>,
    pub native_names: Vec<String>,
    pub export_names: Vec<String>,
    pub gexport_names: Vec<String>,
    /// 宣言されたすべての `extern fn`（使われないものも。宣言順）。ppsbind が使う
    pub externs: Vec<ExternDecl>,
    /// デバッグ情報：コード領域の pc → 文のソースの位置（pc の昇順。spec/debug.md §1.1）
    pub lines: Vec<(u32, Pos)>,
}

/// 型を解決した `extern fn` 宣言
#[derive(Clone, Debug)]
pub struct ExternDecl {
    pub name: String,
    pub pos: Pos,
    pub params: Vec<Ty>,
    /// 引数ごとに、宣言で `str` と書いたか（バインドが C の `const char *`・C++ の `std::string_view` にする）
    pub strs: Vec<bool>,
    pub ret: Option<Ty>,
}

#[derive(Clone, Copy)]
enum Sym {
    Const(usize),
    Global(usize),
    Struct(usize),
    Enum(usize),
    Extern(usize),
    Func(usize),
}

#[derive(Clone, Debug)]
enum CVal {
    /// 型の付いていない整数定数（文脈の型になる。DESIGN.md §4.2）
    Untyped(i64),
    Typed(Ty, u32),
    /// 集約型の const：ROM の表（ref = 0x80000000 | ROM のオフセット）
    Rom(Ty, u32),
    /// スライス・str の const：ref と要素数（DESIGN.md §4.8）
    Pair(Ty, u32, u32),
}

/// リテラルを平らにした 1 つのスカラー：(先頭からのオフセット, 型, 値, 位置)
type LitEnt = (u32, Ty, LitV, Pos);

#[derive(Clone, Debug)]
enum LitV {
    Te(TE),
    /// [e; N] の 2 個目以降：先に書いた同じ位置（このオフセット）の値を写す
    Copy(u32),
}

/// 文字列リテラル（括弧の中も）なら、その中身
fn str_lit_of(e: &Expr) -> Option<&[u8]> {
    match &e.kind {
        ExprKind::Paren(x) => str_lit_of(x),
        ExprKind::Str(s) => Some(s),
        _ => None,
    }
}

/// 集約型のリテラルの式か
fn is_lit(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Paren(x) => is_lit(x),
        ExprKind::ArrayLit(_) | ExprKind::ArrayRep(..) | ExprKind::StructLit(..) => true,
        _ => false,
    }
}

enum CState {
    Todo,
    Busy,
    Done(CVal),
    /// エラーになった（報告済み）
    Failed,
}

struct ConstInfo {
    decl: usize,
    state: CState,
}

struct StructInfo {
    decl: usize,
    /// 0 = 未計算、1 = 計算中（自己包含の検出）、2 = 済み、3 = エラー（報告済み）
    state: u8,
    fields: Vec<(String, Ty, u32)>,
    size: u32,
    align: u32,
}

struct EnumInfo {
    decl: usize,
    repr: Ty,
    /// 0 = 未計算、1 = 計算中、2 = 済み、3 = エラー（報告済み）
    state: u8,
    vals: Vec<(String, u32)>,
}

enum GLoc {
    Cell(u16),
    Mem(u32),
}

struct GlobalInfo {
    decl: usize,
    ty: Option<Ty>,
    loc: GLoc,
}

struct ExternInfo {
    decl: usize,
    params: Vec<Ty>,
    strs: Vec<bool>,
    ret: Option<Ty>,
    id: Option<u8>,
}

struct FuncInfo {
    decl: usize,
    params: Vec<Ty>,
    ret: Option<Ty>,
    /// 引数・戻り値の型を解決したか（0 まだ、1 解決中、2 済み、3 エラー。関数の値が const の中で先に要ることがある）
    sig: u8,
}

/// 関数のコードと、その中の pc → ソースの位置
type Code = (Vec<u8>, Vec<(u32, Pos)>);

/// 型付きの式。定数部分は畳み込み済み。
#[derive(Clone, Debug)]
enum TE {
    Const(u32),
    Rom(u16),
    Local(u8),
    Global(usize),
    Load(Box<Place>, Ty),
    /// 複合代入用：スタックトップの ref を複製して読む（DUP; LD* off）
    DupLoad(u32, Ty),
    Neg(Box<TE>, Ty),
    BitNot(Box<TE>, Ty),
    Not(Box<TE>),
    Bin(BinOp, Box<TE>, Box<TE>, Ty),
    AndAnd(Box<TE>, Box<TE>),
    OrOr(Box<TE>, Box<TE>),
    Cast(Box<TE>, Ty, Ty),
    Call(u16, Vec<TE>),
    CallN(u8, Vec<TE>, Option<Ty>),
    /// 関数の値の呼び出し（CALLI n_args, n_ret）
    CallI(Box<TE>, Vec<TE>, u8, u8),
    /// min（false）・max（true）
    MinMax(bool, Box<TE>, Box<TE>, Ty),
    Abs(Box<TE>, Ty),
    /// 文としてだけ使う組み込み（値を返さない）
    Assert(Box<TE>),
    Trap(u8),
    /// 位置の ref（&x）
    Addr(Box<Place>),
    /// 2 セルの値（スライス：ref と要素数）
    Pair(Box<TE>, Box<TE>),
    /// グローバルのセル（スライスのグローバルの 2 セル目など）
    GCell(u16),
    /// メモリ上のスライス（フィールド・要素。ref u32、要素数 u32 の順）を 2 セルで読む
    LoadPair(Box<Place>),
    /// 2 セルの値の 2 セル目（1 セル目は捨てる）
    Snd(Box<TE>),
    /// スライスの値（2 セル）の要素の番地：添字を BCHKV で調べて IDX size
    IdxP(Box<TE>, Box<TE>, u32),
    /// 範囲 x[a..b]（2 セルの x、a・b は省略できる、要素の大きさ）→ 2 セルのスライス（DESIGN.md §4.8）
    Range(Box<TE>, Option<Box<TE>>, Option<Box<TE>>, u32),
    /// str どうしの比較（隠れた関数を呼ぶ。true なら !=）
    StrEq(Box<TE>, Box<TE>, bool),
    /// Result の is_ok（true）・is_err（false）
    ResTag(Box<TE>, bool),
    /// unwrap_or・err_or：Result（2 セル）、タグが一致しないときの値、一致するタグ
    ResOr(Box<TE>, Box<TE>, u32),
    /// 値を残さない式の並び（print・println）
    Seq(Vec<TE>),
    /// format（DESIGN.md §4.10）：バッファ（2 セル）と、位置を返す呼び出しの並び。呼び出しの引数の
    /// FmtBuf・FmtPos は、バッファと今の位置（一時ローカル）を読む。結果は buf[0..位置]
    Format(Box<TE>, Vec<TE>),
    /// format の中のバッファ（2 セル）
    FmtBuf,
    /// format の中の今の位置
    FmtPos,
    /// 条件で選ぶ（条件、真のとき、偽のとき。どちらも同じセル数）
    Select(Box<TE>, Box<TE>, Box<TE>),
    /// リテラルの一時的な値（DESIGN.md §4.9）：フレーム領域の off に平らにしたリテラルを書き、その ref を積む。
    /// bool は場所が 0 で始まる（ループの外）か
    FrameLit(u32, Vec<LitEnt>, bool),
}

/// print・format の 1 つの部分：文字列の定数か、書き出す値（書式は u32 にまとめたもの。DESIGN.md §4.10）
enum PrintItem {
    Lit(Vec<u8>),
    /// str（bool は "true"・"false" を選ぶ値）、書式
    Str(TE, u32, Pos),
    /// 整数（符号付きか）、書式
    Int(TE, bool, u32, Pos),
    /// f32、書式（桁数があるときだけ Some）
    F32(TE, Option<u32>, Pos),
}

/// 隣り合う文字列の定数を 1 つにまとめる（空のものは捨てる）
/// 文が print・println の呼び出しなら、その (println か, 引数)
fn print_stmt(s: &Stmt) -> Option<(bool, &[Expr])> {
    match &s.kind {
        StmtKind::Expr(Expr { kind: ExprKind::Call(n, args), .. }) if n == "print" || n == "println" => {
            Some((n == "println", args.as_slice()))
        }
        _ => None,
    }
}

/// print・println の文の先頭の、書いたとおりの文字列（文字列リテラル、f"..." の最初の文字の部分、引数のない println の改行）
fn lead_lit(s: &Stmt) -> Option<Vec<u8>> {
    let (ln, args) = print_stmt(s)?;
    let l = match args.first().map(|a| &a.kind) {
        None if ln => b"\n".to_vec(),
        Some(ExprKind::Str(v)) => v.clone(),
        Some(ExprKind::FStr(parts)) => match parts.first() {
            Some(FPartE::Lit(v)) => v.clone(),
            _ => return None,
        },
        _ => return None,
    };
    (!l.is_empty()).then_some(l)
}

fn merge_lits(items: Vec<PrintItem>) -> Vec<PrintItem> {
    let mut out = Vec::new();
    let mut lit: Vec<u8> = Vec::new();
    for it in items {
        match it {
            PrintItem::Lit(s) => lit.extend_from_slice(&s),
            it => {
                if !lit.is_empty() {
                    out.push(PrintItem::Lit(std::mem::take(&mut lit)));
                }
                out.push(it);
            }
        }
    }
    if !lit.is_empty() {
        out.push(PrintItem::Lit(lit));
    }
    out
}

/// 幅に足りない分を左に詰める
fn pad_left(s: &[u8], width: u8, c: u8) -> Vec<u8> {
    let mut v = vec![c; (width as usize).saturating_sub(s.len())];
    v.extend_from_slice(s);
    v
}

/// 書式の文字列（エラーの表示用）
fn spec_text(s: &FmtSpec) -> String {
    let mut t = String::new();
    if s.zero {
        t.push('0');
    }
    if s.width > 0 {
        t += &s.width.to_string();
    }
    if let Some(p) = s.prec {
        t += &format!(".{p}");
    }
    match (s.radix, s.upper) {
        (16, false) => t.push('x'),
        (16, true) => t.push('X'),
        (2, _) => t.push('b'),
        _ => {}
    }
    t
}

/// 定数の整数を書式どおりの文字列にする（std.pico の fmt_i32・fmt_u32 と同じ結果。DESIGN.md §4.10）
fn fmt_int_const(v: i64, t: &Ty, s: &FmtSpec) -> Vec<u8> {
    let neg = v < 0 && t.is_signed();
    let mag = v.unsigned_abs();
    let digits = match (s.radix, s.upper) {
        (16, false) => format!("{mag:x}"),
        (16, true) => format!("{mag:X}"),
        (2, _) => format!("{mag:b}"),
        _ => mag.to_string(),
    };
    let len = digits.len() + neg as usize;
    let pad = (s.width as usize).saturating_sub(len);
    let mut out = Vec::new();
    if !s.zero {
        out.resize(pad, b' ');
    }
    if neg {
        out.push(b'-');
    }
    if s.zero {
        out.resize(out.len() + pad, b'0');
    }
    out.extend_from_slice(digits.as_bytes());
    out
}

/// 2 回読んでも同じで、副作用のない（読むだけの）式
fn simple(te: &TE) -> bool {
    match te {
        TE::Const(_) | TE::Rom(_) | TE::Local(_) | TE::Global(_) | TE::GCell(_) => true,
        TE::Addr(p) => {
            matches!(p.base, Base::Static(_) | Base::Frame(_)) && p.steps.iter().all(|s| matches!(s, Step::Off(_)))
        }
        _ => false,
    }
}

/// 2 回読める 2 セルの値か
fn simple_pair(te: &TE) -> bool {
    matches!(te, TE::Pair(a, b) if simple(a) && simple(b))
}

/// 定数のセルの値（ROM の ref は 0x80000000 | オフセット）
fn const_cell(te: &TE) -> Option<u32> {
    match te {
        TE::Const(v) => Some(*v),
        TE::Rom(o) => Some(0x8000_0000 | *o as u32),
        _ => None,
    }
}

/// 定数のセルの値 → 式（ROM の ref は PUSH_ROM で積む）
fn cell_te(v: u32) -> TE {
    if v & 0x8000_0000 != 0 && v & 0x7FFF_0000 == 0 {
        TE::Rom((v & 0xFFFF) as u16)
    } else {
        TE::Const(v)
    }
}

/// グローバルの集約型の中の位置
#[derive(Clone, Debug)]
struct Place {
    base: Base,
    steps: Vec<Step>,
    /// 書き込めない（ROM の表、& 参照・& スライスの先）
    ro: bool,
}

#[derive(Clone, Debug)]
enum Base {
    /// 静的なアドレス（bit31 が立っていれば ROM）
    Static(u32),
    /// 実行時の ref（参照・スライスの変数など）
    Dyn(Box<TE>),
    /// 今の関数のフレーム領域の中の位置（LADDR。ローカルの集約型とリテラルの一時的な値。DESIGN.md §4.9）
    Frame(u32),
}

impl Place {
    fn stat(base: u32) -> Place {
        Place { base: Base::Static(base), steps: Vec::new(), ro: base & 0x8000_0000 != 0 }
    }
    fn dyn_(te: TE, ro: bool) -> Place {
        Place { base: Base::Dyn(Box::new(te)), steps: Vec::new(), ro }
    }
    fn frame(off: u32) -> Place {
        Place { base: Base::Frame(off), steps: Vec::new(), ro: false }
    }
}

#[derive(Clone, Debug)]
enum Step {
    Off(u32),
    /// 添字（BCHK len; IDX size）
    Index(TE, u32, u32),
    /// スライスの添字（添字, 要素数, size：BCHKV; IDX size）
    IndexV(TE, TE, u32),
}

/// for のループ変数の範囲（0 以上で、次のものより小さい）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoopBound {
    /// 定数より小さい
    Below(u64),
    /// スライスのローカル変数の要素数（2 セル目のローカルの番号）より小さい。ループの中で代入されない
    Len(u8),
}

enum LV {
    Local(u8, Ty),
    Global(usize, Ty),
    Mem(Place, Ty),
}

enum Found {
    Local(u8, Ty),
    /// ローカルの集約型（フレーム領域の中の位置。DESIGN.md §4.9）
    Frame(u32, Ty),
    Sym(Sym),
}

/// 参照・スライスの値の由来（DESIGN.md §4.9）。順に強くなる
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    /// グローバル・ROM・const・文字列リテラル・メモリから読んだ値
    Static,
    /// 参照・スライスの引数（ローカルを指しているかもしれない）
    Param,
    /// ローカルの集約型・リテラルの一時的な値を指す
    Local,
}

struct Local {
    name: String,
    /// 宣言の位置（言語サーバー用）
    pos: Pos,
    slot: u8,
    ty: Ty,
    /// for のループ変数（代入できない）
    ro: bool,
    /// ローカルの集約型ならフレーム領域の中の位置（slot は使わない）
    frame: Option<u32>,
}

/// 組み込みの関数の名前（予約。DESIGN.md §4.7）
pub const BUILTINS: &[&str] = &[
    "min",
    "max",
    "abs",
    "assert",
    "trap",
    "print",
    "println",
    "format",
    "f32_bits",
    "f32_from_bits",
    "Ok",
    "Err",
    "is_ok",
    "is_err",
    "unwrap_or",
    "err_or",
];

/// 配列の要素の番地の再利用（DESIGN.md §4.6）：`base[i]` の番地を隠れローカルに残したもの
#[derive(Clone, Copy, Debug, PartialEq)]
struct AddrCache {
    /// 添字の前までの静的なアドレス（frame ならフレーム領域の中の位置）、添字のローカル、要素数、要素の大きさ
    stat: u32,
    frame: bool,
    idx: u8,
    len: u32,
    size: u32,
    /// 番地を持つ隠れローカル
    slot: u8,
    /// 作った場所（gen_addr で番地を作った回の通し番号）
    site: usize,
}

/// 2 つの合流する経路のどちらでも使える番地だけを残す
fn cache_meet(a: &[AddrCache], b: &[AddrCache]) -> Vec<AddrCache> {
    a.iter().filter(|e| b.contains(e)).copied().collect()
}

struct FnCtx {
    name: String,
    scopes: Vec<Vec<Local>>,
    next: u32,
    max: u32,
    ret: Option<Ty>,
    /// task の本体か（yield を書ける）
    task: bool,
    /// (break 先, continue 先, ラベル)
    loops: Vec<(usize, usize, Option<String>)>,
    /// 次に始めるループのラベル（`LABEL: while ...`。DESIGN.md §4.10）
    next_label: Option<String>,
    em: Emitter,
    /// 一度でも使ったローカル番号（再利用時は 0 で初期化し直す）
    dirty: [bool; 256],
    /// 今の位置で使える要素の番地
    cache: Vec<AddrCache>,
    /// まだ置いていないラベルへのジャンプの時点の cache（合流点で共通部分を取る）
    label_cache: HashMap<usize, Vec<AddrCache>>,
    /// 番地を作った回の数（1 回目と 2 回目で同じ順に数える）
    sites: usize,
    /// 1 回目：その回に作った番地が後で使われたか
    site_hit: Vec<bool>,
    /// 2 回目：番地を隠れローカルに残す回（None なら 1 回目で、すべて残す）
    site_on: Option<Vec<bool>>,
    /// 式の途中の一時ローカルが 255 個を超えた
    temp_overflow: bool,
    /// フレーム領域の大きさ（ローカルの集約型とリテラルの一時的な値。場所は再利用しない。DESIGN.md §4.9）
    frame_size: u32,
    /// 参照・スライスのローカル変数（宣言の位置）の由来。関数のコードを作り直す間も持ち越す（DESIGN.md §4.9）
    origins: HashMap<Pos, Origin>,
    /// 由来が強くなったローカル変数があった（もう一度作り直す）
    origin_grew: bool,
    /// 今の位置で範囲が分かっている for のループ変数（番号, 範囲）。添字の検査を省くのに使う
    loop_bounds: Vec<(u8, LoopBound)>,
    /// 本体の文にエラーがあった（コードは作らない）
    had_err: bool,
    /// 宣言の文がエラーになったローカル変数の名前（使う文のエラーは出さない。DESIGN.md §5）
    bad_locals: HashSet<String>,
}

pub struct Compiler<'a> {
    decls: &'a [Decl],
    syms: HashMap<String, Sym>,
    consts: Vec<ConstInfo>,
    structs: Vec<StructInfo>,
    enums: Vec<EnumInfo>,
    globals: Vec<GlobalInfo>,
    externs: Vec<ExternInfo>,
    funcs: Vec<FuncInfo>,
    /// モジュール内のネイティブ番号 → externs の番号
    natives: Vec<usize>,
    rom: Vec<u8>,
    strs: HashMap<Vec<u8>, u32>,
    fx: Option<FnCtx>,
    const_ctx: bool,
    /// 文の print・println の最後の文字列に足す、次の文の print の先頭の文字列（続けて書く定数をまとめる）
    print_tail: Option<Vec<u8>>,
    /// 文の print・println の先頭から除く文字列（前の文の print に移したもの）
    print_lead: Option<Vec<u8>>,
    globals_size: u32,
    /// 言語サーバー用：名前を使った位置 → 宣言の位置と説明（DESIGN.md §5.1）
    refs: RefCell<BTreeMap<Pos, SymRef>>,
    /// 使われない関数を入れない（DESIGN.md §4.8）。1 回目は None（関数 i の番号は i + 1）で、使う関係を集める。
    /// 2 回目は 1 回目から作った番号の対応（None の関数は入れない）
    fmap: Option<Vec<Option<u16>>>,
    /// 隠れた関数 __str_eq の番号（1 回目は関数の数 + 1、2 回目は使うときだけ Some）
    str_eq: Option<u16>,
    /// 1 回目：今の関数が使う関数（呼び出し・関数の値。__str_eq は関数の数の番号）
    uses: Vec<usize>,
    /// 1 回目：関数ごとの uses
    func_uses: Vec<Vec<usize>>,
    /// 1 回目：いつも残す関数（__init・定数の式から使う関数）
    root_uses: Vec<usize>,
    /// 1 回目：今の関数が名前を引いたグローバル変数・const（`Item`）。関数ごとの分と、いつも残す分（__init・定数の式・型）
    item_uses: RefCell<Vec<Item>>,
    func_items: Vec<Vec<Item>>,
    root_items: RefCell<Vec<Item>>,
    /// 2 回目：入れるグローバル変数・const（None ならすべて。DESIGN.md §4.6）
    live_items: Option<(Vec<bool>, Vec<bool>)>,
    /// コードを作っている関数（__init と定数の式では None）
    cur_fn: Option<usize>,
    /// 集めたエラー（見つけた順）と、その上限（DESIGN.md §5）
    errors: Vec<Diag>,
    max_errors: usize,
    /// エラーになったトップレベルの宣言の名前（使う宣言・文のエラーは出さない）
    bad_names: HashSet<String>,
    /// format のコードを作っている間のバッファ（ref・要素数）と位置（DESIGN.md §4.10）
    fmt_ctx: Option<(TE, TE, TE)>,
    /// `?` を文の先頭に出して取っておいた値（ExprKind::Hidden の番号。DESIGN.md §10.13）
    hidden_vals: Vec<(TE, Ty)>,
    /// ジェネリクスの雛形（名前 → 宣言の番号。DESIGN.md §10.13）
    templates: HashMap<String, usize>,
    /// この回のコンパイルで足りなかった具体化
    needs: Vec<Need>,
}

fn kw_type_name(n: &str) -> bool {
    Ty::from_name(n).is_some()
}

/// ネイティブ関数の型シグネチャ（spec/bytecode.md §6）。ppsbind も使う。
pub fn native_sig(params: &[Ty], ret: Option<&Ty>) -> u16 {
    let mut codes = vec![ret.map_or(0, Ty::code)];
    codes.extend(params.iter().map(Ty::code));
    sig(&codes)
}

/// コンパイルする。最初のエラーを返す
pub fn compile(decls: &[Decl]) -> Res<Output> {
    compile_analyze(decls, 1).0.map_err(|mut e| e.swap_remove(0))
}

/// 名前を引いたトップレベルの宣言のうち、使われなければ外せるもの（DESIGN.md §4.6）
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Item {
    Global(usize),
    Const(usize),
}

/// グローバル変数の初期化式に副作用がない（トラップもしない）か。使われないグローバル変数を外せるのはこのときだけ
fn pure_init(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Ident(_) => true,
        ExprKind::Unary(_, a)
        | ExprKind::Cast(a, _)
        | ExprKind::Paren(a)
        | ExprKind::Ref(a, _)
        | ExprKind::Field(a, _) => pure_init(a),
        ExprKind::Binary(o, a, b) => !matches!(o, BinOp::Div | BinOp::Rem) && pure_init(a) && pure_init(b),
        ExprKind::If(c, a, b) => pure_init(c) && pure_init(a) && pure_init(b),
        ExprKind::ArrayLit(es) => es.iter().all(pure_init),
        ExprKind::ArrayRep(a, n) => pure_init(a) && pure_init(n),
        ExprKind::StructLit(_, fs) => fs.iter().all(|(_, _, e)| pure_init(e)),
        _ => false,
    }
}

/// 文の（その文の直下の）式に `?` があるか
fn stmt_has_try(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Var { init: Some(e), .. } | StmtKind::Expr(e) | StmtKind::Return(Some(e)) => expr_has_try(e),
        StmtKind::Assign { target, value, .. } => expr_has_try(target) || expr_has_try(value),
        StmtKind::If { cond, .. } | StmtKind::While { cond, .. } => expr_has_try(cond),
        StmtKind::Match { subject, .. } => expr_has_try(subject),
        StmtKind::For { start, end, .. } => expr_has_try(start) || expr_has_try(end),
        _ => false,
    }
}

fn expr_has_try(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Try(_) => true,
        ExprKind::Unary(_, x)
        | ExprKind::Cast(x, _)
        | ExprKind::Field(x, _)
        | ExprKind::Paren(x)
        | ExprKind::Ref(x, _)
        | ExprKind::Deref(x) => expr_has_try(x),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::ArrayRep(a, b) => {
            expr_has_try(a) || expr_has_try(b)
        }
        ExprKind::Range(x, a, b) => expr_has_try(x) || a.iter().chain(b).any(|y| expr_has_try(y)),
        ExprKind::Call(_, xs) | ExprKind::ArrayLit(xs) => xs.iter().any(expr_has_try),
        ExprKind::CallV(f, xs) => expr_has_try(f) || xs.iter().any(expr_has_try),
        ExprKind::StructLit(_, fs) => fs.iter().any(|(_, _, x)| expr_has_try(x)),
        ExprKind::If(c, a, b) => expr_has_try(c) || expr_has_try(a) || expr_has_try(b),
        ExprKind::FStr(ps) => ps.iter().any(|p| matches!(p, FPartE::Expr(x, _) if expr_has_try(x))),
        _ => false,
    }
}

fn new_compiler(decls: &[Decl], fmap: Option<Vec<Option<u16>>>) -> Compiler<'_> {
    Compiler {
        decls,
        syms: HashMap::new(),
        consts: Vec::new(),
        structs: Vec::new(),
        enums: Vec::new(),
        globals: Vec::new(),
        externs: Vec::new(),
        funcs: Vec::new(),
        natives: Vec::new(),
        rom: Vec::new(),
        strs: HashMap::new(),
        fx: None,
        const_ctx: false,
        print_tail: None,
        print_lead: None,
        globals_size: 0,
        refs: RefCell::new(BTreeMap::new()),
        fmap,
        str_eq: None,
        uses: Vec::new(),
        func_uses: Vec::new(),
        root_uses: Vec::new(),
        item_uses: RefCell::new(Vec::new()),
        func_items: Vec::new(),
        root_items: RefCell::new(Vec::new()),
        live_items: None,
        cur_fn: None,
        errors: Vec::new(),
        max_errors: 1,
        bad_names: HashSet::new(),
        fmt_ctx: None,
        hidden_vals: Vec::new(),
        templates: HashMap::new(),
        needs: Vec::new(),
    }
}

/// 名前の1か所の使用（または宣言）：位置、長さ（文字数）、宣言の位置、説明
#[derive(Clone, Debug, PartialEq)]
pub struct SymRef {
    pub pos: Pos,
    pub len: u32,
    pub def: Pos,
    pub info: String,
}

/// トップレベルの名前（補完用）
#[derive(Clone, Debug, PartialEq)]
pub struct TopName {
    pub name: String,
    /// const・var・struct・enum・extern・fn
    pub kind: &'static str,
    pub info: String,
    pub pos: Pos,
    /// 構造体のフィールド・enum の値（`.` の後の補完とアウトライン）：(名前, 説明, 位置)
    pub members: Vec<(String, String, Pos)>,
}

/// 言語サーバー用の解析結果。コンパイルがエラーで止まっても、止まるまでに集めたものを返す
#[derive(Clone, Debug, Default)]
pub struct Analysis {
    /// 位置の順
    pub refs: Vec<SymRef>,
    pub names: Vec<TopName>,
}

/// コンパイルして、言語サーバー用の解析結果も返す。エラーは `max_errors` 個まで集める（見つけた順、1 つ以上）
pub fn compile_analyze(decls: &[Decl], max_errors: usize) -> (Result<Output, Vec<Diag>>, Analysis) {
    // ジェネリクスがあるとき、上限で早く止まると、具体化した後に見つかるはずの（順の早い）エラーを逃す。
    // 多めに集めてから切り詰め、上限を変えても最初のエラーが変わらないようにする
    if decls.iter().any(|d| !d.generics.is_empty()) {
        let (r, a) = compile_expanding(decls, max_errors.max(1000));
        let r = r.map_err(|mut e| {
            e.truncate(max_errors.max(1));
            e
        });
        return (r, a);
    }
    compile_expanding(decls, max_errors)
}

fn compile_expanding(decls: &[Decl], max_errors: usize) -> (Result<Output, Vec<Diag>>, Analysis) {
    // ジェネリクス：足りない具体化があれば、宣言を足して最初からやり直す（DESIGN.md §10.13）
    let mut owned: Option<Vec<Decl>> = None;
    for _ in 0..64 {
        let cur: &[Decl] = owned.as_deref().unwrap_or(decls);
        let (r, a, needs) = compile_analyze_once(cur, max_errors);
        if needs.is_empty() {
            return (r, a);
        }
        let mut v = cur.to_vec();
        let mut added = false;
        for n in &needs {
            let name = inst_name(&n.template, &n.args);
            if v.iter().any(|d| d.name == name) {
                continue;
            }
            let Some(t) = v.iter().find(|d| d.name == n.template && !d.generics.is_empty()) else { continue };
            if let Some(d) = instantiate(t, &n.args) {
                v.push(d);
                added = true;
            }
        }
        if !added || v.len() > decls.len() + 1024 {
            return (r, a);
        }
        owned = Some(v);
    }
    let cur: &[Decl] = owned.as_deref().unwrap_or(decls);
    let mut e = Diag::new(Pos::default(), "too many nested generic instantiations (max 64 levels)");
    e.cascade = false;
    let (_, a, _) = compile_analyze_once(cur, max_errors);
    (Err(vec![e]), a)
}

fn compile_analyze_once(decls: &[Decl], max_errors: usize) -> (Result<Output, Vec<Diag>>, Analysis, Vec<Need>) {
    let mut c = new_compiler(decls, None);
    c.max_errors = max_errors.max(1);
    let r = c.run_collect();
    c.fx = None;
    let a = c.analysis();
    let needs = std::mem::take(&mut c.needs);
    let r = match r {
        // 具体化が足りないときは、結果は捨ててやり直す（文の途中で止まって使った関数の記録が欠けるので、番号を詰める 2 回目は試さない）
        Ok(out) if !needs.is_empty() => Ok(out),
        Ok(out) => match c.dce_map() {
            // 使われない関数・グローバル変数・const があれば、番号を詰めてもう一度コンパイルする（解析結果は 1 回目のもの：
            // 使われない関数の中のホバーなども出せる）
            Some((fmap, str_eq, live)) => {
                let mut c2 = new_compiler(decls, Some(fmap));
                c2.str_eq = str_eq;
                c2.live_items = Some(live);
                c2.max_errors = c.max_errors;
                c2.run_collect()
            }
            None => Ok(out),
        },
        Err(e) => Err(e),
    };
    (r, a, needs)
}

impl<'a> Compiler<'a> {
    /// run を動かし、エラーを集めて返す
    fn run_collect(&mut self) -> Result<Output, Vec<Diag>> {
        match self.run() {
            Ok(out) if self.errors.is_empty() => Ok(out),
            r => {
                if let Err(e) = r {
                    push_diag(&mut self.errors, e, self.max_errors);
                }
                if self.errors.is_empty() {
                    self.errors.push(Diag::new(Pos::default(), "internal compiler error: an error was not reported"));
                }
                self.errors.truncate(self.max_errors);
                Err(std::mem::take(&mut self.errors))
            }
        }
    }

    /// エラーを記録して続ける（DESIGN.md §5）。上限に達したら Err（止める）
    fn report(&mut self, e: Diag) -> Res<()> {
        if push_diag(&mut self.errors, e, self.max_errors) {
            return Err(Diag::cascade());
        }
        Ok(())
    }

    /// トップレベルの宣言 `i` のエラーを記録し、その名前をエラーとして覚える。
    /// エラーになった名前を使う宣言のエラーは出さない
    fn report_decl(&mut self, i: usize, e: Diag, uses: &[&Expr], tys: &[&TypeExpr]) -> Res<()> {
        let quiet = self.mentions_bad(uses, tys);
        self.bad_names.insert(self.decls[i].name.clone());
        self.report(if quiet { Diag::cascade() } else { e })
    }

    fn run(&mut self) -> Res<Output> {
        let decls = self.decls;
        // 1. 名前を集める
        for (i, d) in decls.iter().enumerate() {
            if !d.generics.is_empty() {
                // ジェネリクスの雛形：使われた型の引数ごとの具体化が、別の宣言として足される（generic.rs）
                if matches!(d.kind, DeclKind::Fn { export: true, .. }) {
                    self.report(Diag::new(d.pos, "an exported function cannot have type parameters"))?;
                } else if !matches!(d.kind, DeclKind::Fn { .. } | DeclKind::Struct { .. })
                    || self.templates.contains_key(&d.name)
                {
                    self.report(Diag::new(
                        d.pos,
                        format!("'{}' cannot have type parameters or is already declared", d.name),
                    ))?;
                } else {
                    self.templates.insert(d.name.clone(), i);
                }
                continue;
            }
            if kw_type_name(&d.name) {
                self.report(Diag::new(d.pos, format!("'{}' is a built-in type name", d.name)))?;
                continue;
            }
            if BUILTINS.contains(&d.name.as_str()) {
                self.report(Diag::new(d.pos, format!("'{}' is a built-in function", d.name)))?;
                continue;
            }
            if self.syms.contains_key(&d.name) {
                self.report(Diag::new(d.pos, format!("'{}' is already declared", d.name)))?;
                continue;
            }
            let sym = match &d.kind {
                DeclKind::Const { .. } => {
                    self.consts.push(ConstInfo { decl: i, state: CState::Todo });
                    Sym::Const(self.consts.len() - 1)
                }
                DeclKind::Var { .. } => {
                    self.globals.push(GlobalInfo { decl: i, ty: None, loc: GLoc::Cell(0) });
                    Sym::Global(self.globals.len() - 1)
                }
                DeclKind::Struct { .. } => {
                    self.structs.push(StructInfo { decl: i, state: 0, fields: Vec::new(), size: 0, align: 1 });
                    Sym::Struct(self.structs.len() - 1)
                }
                DeclKind::Enum { repr, .. } => {
                    let r = match repr {
                        None => Ty::U8,
                        Some(TypeExpr::Named(n, p)) => match Ty::from_name(n) {
                            Some(t) if t.is_int() => t,
                            _ => {
                                let m = format!("the type of an enum must be an integer type, found '{n}'");
                                self.report(Diag::new(*p, m))?;
                                Ty::U8
                            }
                        },
                        Some(t) => {
                            self.report(Diag::new(t.pos(), "the type of an enum must be an integer type"))?;
                            Ty::U8
                        }
                    };
                    self.enums.push(EnumInfo { decl: i, repr: r, state: 0, vals: Vec::new() });
                    Sym::Enum(self.enums.len() - 1)
                }
                DeclKind::Extern { .. } => {
                    self.externs.push(ExternInfo {
                        decl: i,
                        params: Vec::new(),
                        strs: Vec::new(),
                        ret: None,
                        id: None,
                    });
                    Sym::Extern(self.externs.len() - 1)
                }
                DeclKind::Fn { .. } => {
                    self.funcs.push(FuncInfo { decl: i, params: Vec::new(), ret: None, sig: 0 });
                    Sym::Func(self.funcs.len() - 1)
                }
            };
            self.syms.insert(d.name.clone(), sym);
        }
        if self.funcs.len() >= 0xFFFE {
            return err(Pos::default(), "too many functions");
        }
        if self.fmap.is_none() {
            self.str_eq = Some(self.funcs.len() as u16 + 1);
            self.func_uses = vec![Vec::new(); self.funcs.len()];
            self.func_items = vec![Vec::new(); self.funcs.len()];
        }

        // 2. 構造体レイアウトと定数
        // エラーになったものは layout などが覚え、使うところでは続いて起きたエラー（出さない）にする
        for i in 0..self.structs.len() {
            if let Err(e) = self.layout(i) {
                self.report(e)?;
            }
        }
        for i in 0..self.enums.len() {
            if let Err(e) = self.enum_vals(i) {
                self.report(e)?;
            }
        }
        for i in 0..self.consts.len() {
            if matches!(&self.live_items, Some((_, c)) if !c[i]) {
                continue;
            }
            if let Err(e) = self.const_val(i) {
                self.report(e)?;
            }
        }

        // 3. 関数・ネイティブの型
        for i in 0..self.externs.len() {
            if let Err(e) = self.extern_sig(i) {
                let d = self.externs[i].decl;
                let DeclKind::Extern { params, ret } = &decls[d].kind else { unreachable!() };
                let tys: Vec<&TypeExpr> = params.iter().map(|p| &p.ty).chain(ret).collect();
                self.report_decl(d, e, &[], &tys)?;
            }
        }
        for i in 0..self.funcs.len() {
            if let Err(e) = self.func_sig(i) {
                self.report(e)?;
            }
        }

        // 4. グローバルの配置：スカラーはセル 0 から宣言順、集約型はその後ろに 4 バイト境界で
        let mut cells = 0u32;
        let mut aggs = Vec::new();
        for i in 0..self.globals.len() {
            if matches!(&self.live_items, Some((g, _)) if !g[i]) {
                continue;
            }
            let d = &decls[self.globals[i].decl];
            let DeclKind::Var { ty, init, .. } = &d.kind else { unreachable!() };
            if let Some(te) = ty {
                let t = match self.resolve_ty(te) {
                    Ok(t) => t,
                    Err(e) => {
                        self.report_decl(self.globals[i].decl, e, &[], &[te])?;
                        continue;
                    }
                };
                if matches!(t, Ty::Result(..)) {
                    let e = Diag::new(
                        d.pos,
                        "global variables cannot be Result (use it as a local variable, parameter or return value)",
                    );
                    self.report_decl(self.globals[i].decl, e, &[], &[])?;
                    continue;
                }
                // 1 セルの参照には空にあたる値がない（スライスと str は空で始まる。DESIGN.md §4.8）
                if init.is_none() && self.has_ref(&t) {
                    let e = Diag::new(d.pos, format!("a variable of type {} needs an initial value", self.tn(&t)));
                    self.report_decl(self.globals[i].decl, e, &[], &[])?;
                    continue;
                }
                if t.is_aggregate() {
                    aggs.push(i);
                }
                self.globals[i].ty = Some(t);
            }
            match self.globals[i].ty.clone() {
                Some(t) if t.is_aggregate() => {}
                t => {
                    self.globals[i].loc = GLoc::Cell(cells as u16);
                    cells += t.as_ref().map_or(1, Ty::cells);
                }
            }
        }
        // スカラーのセルは LDG・STG の u16 で届く数まで。集約型は 64KB を超えてよい（DESIGN.md §4.9）
        if cells > 0x1_0000 {
            return err(Pos::default(), format!("too many scalar global variables ({cells} cells, max 65536)"));
        }
        let mut off = cells as u64 * 4;
        for i in aggs {
            let t = self.globals[i].ty.clone().unwrap();
            off = (off + 3) & !3;
            if off > 0x7FFF_FFFF {
                break;
            }
            self.globals[i].loc = GLoc::Mem(off as u32);
            off += self.size_of(&t) as u64;
        }
        let total = (off + 3) & !3;
        if total > 0x7FFF_FFFC {
            return err(Pos::default(), format!("global variables use {total} bytes (max 2147483644)"));
        }
        self.globals_size = total as u32;

        // 5. 関数0（__init）：グローバルの初期化式を宣言順に実行する
        let mut codes = Vec::new();
        let mut n_locals = Vec::new();
        self.fx = Some(FnCtx::new("__init", None));
        self.em().begin_body(0);
        for i in 0..self.globals.len() {
            if matches!(&self.live_items, Some((g, _)) if !g[i]) {
                continue;
            }
            let d = &decls[self.globals[i].decl];
            let DeclKind::Var { ty, init: Some(e), .. } = &d.kind else { continue };
            if self.bad_names.contains(&d.name) {
                continue;
            }
            if let Err(x) = self.init_global(i) {
                let tys: Vec<&TypeExpr> = ty.iter().collect();
                self.report_decl(self.globals[i].decl, x, &[e], &tys)?;
            }
        }
        if !self.errors.is_empty() {
            // コードは作らず、関数の本体のエラーを集める
            self.fx = None;
            for i in 0..self.funcs.len() {
                if self.funcs[i].sig == 2 {
                    self.cur_fn = Some(i);
                    if let Err(e) = self.gen_fn(i) {
                        self.report(e)?;
                    }
                    self.cur_fn = None;
                }
            }
            return Err(Diag::cascade());
        }
        self.em().op(op::RET);
        let fx = self.fx.take().unwrap();
        if fx.temp_overflow {
            return err(Pos::default(), "too many temporaries in global initializers");
        }
        codes.push(fx.em.encode_lines().map_err(|m| Diag::new(Pos::default(), m))?);
        // 初期化式の min・max などが使う一時ローカル
        n_locals.push(fx.max as u8);
        // 初期化式のリテラルの一時的な値（DESIGN.md §4.9）
        let mut frames = vec![fx.frame_size as u16];

        // 6. 関数本体（2 回目は使う関数だけ。DESIGN.md §4.8）
        // 入れる関数の並び：Some(i) は関数 i、None は隠れた関数 __str_eq
        let mut order: Vec<Option<usize>> = Vec::new();
        for i in 0..self.funcs.len() {
            if matches!(&self.fmap, Some(m) if m[i].is_none()) {
                continue;
            }
            self.cur_fn = Some(i);
            let r = self.gen_fn(i);
            self.cur_fn = None;
            let (code, nl, fs) = match r {
                Ok(x) => x,
                Err(e) => {
                    // ほかの関数の本体のエラーも集める（DESIGN.md §5）
                    self.report(e)?;
                    continue;
                }
            };
            frames.push(fs);
            if self.fmap.is_none() {
                let mut u = std::mem::take(&mut self.uses);
                u.sort_unstable();
                u.dedup();
                self.func_uses[i] = u;
                let mut it = std::mem::take(self.item_uses.get_mut());
                it.sort_unstable();
                it.dedup();
                self.func_items[i] = it;
            }
            codes.push(code);
            n_locals.push(nl);
            order.push(Some(i));
        }
        if !self.errors.is_empty() {
            return Err(Diag::cascade());
        }
        // 1 回目は __str_eq を使う関数がどれかでも入れる（2 回目に要らなくなれば消える）
        let str_eq_used = match &self.fmap {
            None => self.func_uses.iter().chain([&self.root_uses]).any(|u| u.contains(&self.funcs.len())),
            Some(_) => self.str_eq.is_some(),
        };
        if str_eq_used {
            let (code, nl) = self.gen_str_eq()?;
            codes.push(code);
            n_locals.push(nl);
            frames.push(0);
            order.push(None);
        }

        // 7. モジュール
        let mut m = Module { globals_size: self.globals_size, ..Default::default() };
        let mut used_f32 = false;
        let mut func_names = vec!["__init".to_string()];
        let mut export_names = Vec::new();
        let mut lines = Vec::new();
        for (k, (code, ls)) in codes.iter().enumerate() {
            let (n_args, n_ret) = match k.checked_sub(1).map(|k| order[k]) {
                None => (0, 0),
                Some(None) => (4, 1),
                Some(Some(i)) => {
                    let f = &self.funcs[i];
                    (f.params.iter().map(Ty::cells).sum::<u32>() as u8, f.ret.as_ref().map_or(0, Ty::cells) as u8)
                }
            };
            let is_task = matches!(k.checked_sub(1).and_then(|k| order[k]), Some(i) if matches!(decls[self.funcs[i].decl].kind, DeclKind::Fn { task: true, .. }));
            let off = m.code.len() as u32;
            m.funcs.push(Func {
                code_off: off,
                n_args,
                n_locals: n_locals[k],
                max_stack: 0,
                n_ret,
                frame_size: frames[k],
                task: is_task,
            });
            m.code.extend_from_slice(code);
            lines.extend(ls.iter().map(|&(pc, pos)| (off + pc, pos)));
        }
        for (k, o) in order.iter().enumerate() {
            let Some(i) = *o else {
                func_names.push("__str_eq".to_string());
                continue;
            };
            let d = &decls[self.funcs[i].decl];
            func_names.push(d.name.clone());
            if let DeclKind::Fn { export: true, .. } = d.kind {
                m.exports.push(Export { name_hash: fnv1a(&d.name), func: (k + 1) as u16 });
                export_names.push(d.name.clone());
            }
        }
        // export var（DESIGN.md §4.7）：ホストが名前で引くグローバル
        let mut gexport_names = Vec::new();
        for g in &self.globals {
            let d = &decls[g.decl];
            let DeclKind::Var { export: true, .. } = d.kind else { continue };
            let t = g.ty.clone().unwrap();
            let ok = match &t {
                Ty::I32 | Ty::U32 | Ty::F32 | Ty::Bool => true,
                Ty::Enum(_, r) => matches!(**r, Ty::I32 | Ty::U32),
                t => t.is_aggregate(),
            };
            if !ok {
                return err(
                    d.pos,
                    format!(
                        "an export var cannot have type {} (use i32, u32, f32, bool, an enum of i32 or u32, an array or a struct)",
                        self.tn(&t)
                    ),
                );
            }
            let (off, size) = match g.loc {
                GLoc::Cell(c) => (c as u32 * 4, 4),
                GLoc::Mem(o) => (o, self.size_of(&t)),
            };
            m.gexports.push(GExport { name_hash: fnv1a(&d.name), off, size });
            gexport_names.push(d.name.clone());
        }
        let mut gh: Vec<u32> = m.gexports.iter().map(|g| g.name_hash).collect();
        gh.sort_unstable();
        if gh.windows(2).any(|w| w[0] == w[1]) {
            return err(Pos::default(), "two export var names have the same FNV-1a hash");
        }
        let mut native_names = Vec::new();
        for &e in &self.natives {
            let x = &self.externs[e];
            let name = &decls[x.decl].name;
            let sig = native_sig(&x.params, x.ret.as_ref());
            m.natives.push(Native {
                name_hash: fnv1a(name),
                n_args: x.params.iter().map(Ty::cells).sum::<u32>() as u8,
                n_ret: x.ret.is_some() as u8,
                sig,
            });
            native_names.push(name.clone());
        }
        let mut hashes: Vec<u32> = m.natives.iter().map(|n| n.name_hash).collect();
        hashes.sort_unstable();
        if hashes.windows(2).any(|w| w[0] == w[1]) {
            return err(Pos::default(), "two native function names have the same FNV-1a hash");
        }
        while !self.rom.len().is_multiple_of(4) {
            self.rom.push(0);
        }
        if self.rom.len() > 0x7FFF_FFFF {
            return err(Pos::default(), "constant tables and string literals use more than 2GB of ROM");
        }
        m.rom = std::mem::take(&mut self.rom);
        for f in 0..m.funcs.len() {
            let (s, e) = m.func_range(f);
            let mut pc = s;
            while pc < e {
                let ins = ppstools::decode::decode(&m.code, pc, e).map_err(|x| Diag::new(Pos::default(), x))?;
                used_f32 |= opcodes::by_code(m.code[pc]).is_some_and(|o| o.f32);
                pc += ins.len;
            }
        }
        if used_f32 {
            m.flags |= FLAG_F32;
        }
        for f in 0..m.funcs.len() {
            let pos = match f.checked_sub(1).map(|k| order[k]) {
                Some(Some(i)) => decls[self.funcs[i].decl].pos,
                _ => Pos::default(),
            };
            m.funcs[f].max_stack = stack::max_stack(&m, f).map_err(|x| {
                if x.contains("max_stack") || x.contains("254") {
                    Diag::new(pos, "expression too deep (value stack would exceed 254 cells)")
                } else {
                    Diag::new(pos, format!("internal compiler error: {x}"))
                }
            })?;
        }
        let externs = self
            .externs
            .iter()
            .map(|e| ExternDecl {
                name: self.decls[e.decl].name.clone(),
                pos: self.decls[e.decl].pos,
                params: e.params.clone(),
                strs: e.strs.clone(),
                ret: e.ret.clone(),
            })
            .collect();
        Ok(Output { module: m, func_names, native_names, export_names, gexport_names, externs, lines })
    }

    /// グローバル変数 `i` の初期化式のコード（__init の中）
    fn init_global(&mut self, i: usize) -> Res<()> {
        let d = &self.decls[self.globals[i].decl];
        let DeclKind::Var { init: Some(e), .. } = &d.kind else { return Ok(()) };
        self.em().mark(d.pos);
        let want = self.globals[i].ty.clone();
        if let (Some(t), GLoc::Mem(off)) = (&want, &self.globals[i].loc) {
            // 集約型の初期値（DESIGN.md §4.7）
            let dst = Place::stat(*off);
            return self.store_agg(&dst, &t.clone(), e, true);
        }
        let (te, t) = self.check(e, want.as_ref())?;
        let te = if let Some(w) = &want {
            self.conv(w, te, &t, e.pos)?
        } else if let Ty::Slice(..) = t {
            return err(e.pos, "a global variable of a slice type needs its type written");
        } else {
            te
        };
        let t = want.unwrap_or(t);
        if matches!(t, Ty::Ref(..) | Ty::Slice(..)) {
            self.check_static(&te, expr_start(e))?;
        }
        self.globals[i].ty = Some(t.clone());
        let zero = |x: &TE| matches!(x, TE::Const(0));
        let is_zero = match &te {
            TE::Pair(a, b) => zero(a) && zero(b),
            te => zero(te),
        };
        if !is_zero {
            self.gen(&te);
            let GLoc::Cell(c) = self.globals[i].loc else { unreachable!() };
            if t.cells() == 2 {
                self.em().imm(op::STG, (c + 1) as i64);
            }
            self.em().imm(op::STG, c as i64);
        }
        Ok(())
    }

    /// 1 回目の結果から、使われない関数を除いた番号の対応と、入れるグローバル変数・const を作る。
    /// 除くものがなければ None（1 回目のままでよい）
    #[allow(clippy::type_complexity)]
    fn dce_map(&self) -> Option<(Vec<Option<u16>>, Option<u16>, (Vec<bool>, Vec<bool>))> {
        let n = self.funcs.len();
        let mut live = vec![false; n + 1];
        let mut work: Vec<usize> = self.root_uses.clone();
        for (i, f) in self.funcs.iter().enumerate() {
            if let DeclKind::Fn { export: true, .. } = self.decls[f.decl].kind {
                work.push(i);
            }
        }
        while let Some(i) = work.pop() {
            if live[i] {
                continue;
            }
            live[i] = true;
            if i < n {
                work.extend(self.func_uses[i].iter().copied());
            }
        }
        // グローバル変数：export var、初期化式に副作用のあるもの、使う関数・__init・定数の式から名前を引いたものを残す
        let mut glive: Vec<bool> = self
            .globals
            .iter()
            .map(|g| match &self.decls[g.decl].kind {
                DeclKind::Var { export: true, .. } => true,
                DeclKind::Var { init: Some(e), .. } => !pure_init(e),
                _ => false,
            })
            .collect();
        let mut clive = vec![false; self.consts.len()];
        let used = self.func_items.iter().enumerate().filter(|&(i, _)| live[i]).flat_map(|(_, u)| u);
        for it in used.chain(self.root_items.borrow().iter()) {
            match *it {
                Item::Global(g) => glive[g] = true,
                Item::Const(c) => clive[c] = true,
            }
        }
        if live[..n].iter().all(|&l| l) && glive.iter().all(|&l| l) && clive.iter().all(|&l| l) {
            return None;
        }
        let mut next = 1u16;
        let fmap = live[..n]
            .iter()
            .map(|&l| {
                l.then(|| {
                    next += 1;
                    next - 1
                })
            })
            .collect();
        Some((fmap, live[n].then_some(next), (glive, clive)))
    }

    /// 関数 i（0 から）のモジュールでの番号
    fn fidx(&self, i: usize) -> u16 {
        match &self.fmap {
            None => i as u16 + 1,
            Some(m) => m[i].expect("a used function is in the map"),
        }
    }

    /// 1 回目：関数 i（関数の数なら __str_eq）を使ったことを記録する
    fn note_use(&mut self, i: usize) {
        if self.fmap.is_some() {
            return;
        }
        if self.const_ctx || self.cur_fn.is_none() {
            self.root_uses.push(i);
        } else {
            self.uses.push(i);
        }
    }

    // ---- 型 ----

    fn tn(&self, t: &Ty) -> String {
        match t {
            Ty::Bool => "bool".into(),
            Ty::I8 => "i8".into(),
            Ty::U8 => "u8".into(),
            Ty::I16 => "i16".into(),
            Ty::U16 => "u16".into(),
            Ty::I32 => "i32".into(),
            Ty::U32 => "u32".into(),
            Ty::F32 => "f32".into(),
            t if *t == Ty::Slice(Box::new(Ty::U8), false) => "str".into(),
            Ty::Arr(e, n) => format!("[{}; {n}]", self.tn(e)),
            Ty::Struct(i) => self.decls[self.structs[*i].decl].name.clone(),
            Ty::Enum(i, _) => self.decls[self.enums[*i].decl].name.clone(),
            Ty::Ref(t, m) => format!("&{}{}", if *m { "mut " } else { "" }, self.tn(t)),
            Ty::Slice(t, m) => format!("&{}[{}]", if *m { "mut " } else { "" }, self.tn(t)),
            Ty::Result(t, e) => format!("Result<{}, {}>", self.tn(t), self.tn(e)),
            Ty::Fn(ps, r) => {
                let ps: Vec<String> = ps.iter().map(|p| self.tn(p)).collect();
                match r {
                    Some(r) => format!("fn({}) -> {}", ps.join(", "), self.tn(r)),
                    None => format!("fn({})", ps.join(", ")),
                }
            }
        }
    }

    fn not_local_msg(&self, t: &Ty, what: &str) -> String {
        if t.is_aggregate() {
            let hint =
                if what == "parameter" { format!(" (pass a reference: &{})", self.tn(t)) } else { String::new() };
            format!(
                "{what} of type {} is not allowed: arrays and structs cannot be passed or returned by value{hint}",
                self.tn(t)
            )
        } else {
            format!("{what} of type {} is not allowed", self.tn(t))
        }
    }

    fn ret_ty(&mut self, ret: &Option<TypeExpr>) -> Res<Option<Ty>> {
        let Some(r) = ret else { return Ok(None) };
        let t = self.resolve_ty(r)?;
        if !t.is_value() {
            return err(r.pos(), self.not_local_msg(&t, "return type"));
        }
        Ok(Some(t))
    }

    /// 値を want の型にする。自動の変換は &mut X → &X、&[T; N] → &[T]、&mut [T; N] → &mut [T]、
    /// &mut [T] → &[T] だけ（DESIGN.md §4.7）
    fn conv(&self, want: &Ty, te: TE, got: &Ty, pos: Pos) -> Res<TE> {
        match (want, got) {
            (w, g) if w == g => Ok(te),
            (Ty::Ref(a, false), Ty::Ref(b, true)) if a == b => Ok(te),
            (Ty::Slice(el, wm), Ty::Ref(arr, gm)) if !*wm || *gm => match &**arr {
                Ty::Arr(bel, n) if bel == el => Ok(TE::Pair(Box::new(te), Box::new(TE::Const(*n)))),
                _ => self.expect_ty(want, got, pos).map(|_| te),
            },
            (Ty::Slice(a, false), Ty::Slice(b, true)) if a == b => Ok(te),
            _ => {
                if matches!(want, Ty::Ref(..) | Ty::Slice(..)) && got.is_aggregate() {
                    return err(
                        pos,
                        format!(
                            "mismatched types: expected {}, found {} (make a reference with '&')",
                            self.tn(want),
                            self.tn(got)
                        ),
                    );
                }
                self.expect_ty(want, got, pos).map(|_| te)
            }
        }
    }

    fn expect_ty(&self, want: &Ty, got: &Ty, pos: Pos) -> Res<()> {
        if want != got {
            return err(pos, format!("mismatched types: expected {}, found {}", self.tn(want), self.tn(got)));
        }
        Ok(())
    }

    fn resolve_ty(&mut self, t: &TypeExpr) -> Res<Ty> {
        match t {
            TypeExpr::Named(n, pos) => {
                if let Some(t) = Ty::from_name(n) {
                    return Ok(t);
                }
                if let Some(sym) = self.syms.get(n) {
                    self.note_sym(n, *pos, *sym);
                }
                match self.syms.get(n) {
                    Some(Sym::Struct(i)) => {
                        let i = *i;
                        self.layout(i)?;
                        Ok(Ty::Struct(i))
                    }
                    Some(Sym::Enum(i)) => Ok(Ty::Enum(*i, Box::new(self.enums[*i].repr.clone()))),
                    Some(_) => err(*pos, format!("'{n}' is not a type")),
                    None => err(*pos, format!("unknown type '{n}'")),
                }
            }
            TypeExpr::Ref(inner, m, pos) => {
                let t = self.resolve_ty(inner)?;
                if !t.is_aggregate() {
                    return err(*pos, format!("a reference can only point to an array or struct, not {}", self.tn(&t)));
                }
                Ok(Ty::Ref(Box::new(t), *m))
            }
            TypeExpr::Slice(elem, m, _) => {
                let t = self.resolve_ty(elem)?;
                if !(t.is_scalar() || t.is_aggregate()) {
                    return err(elem.pos(), format!("slices of {} are not allowed", self.tn(&t)));
                }
                Ok(Ty::Slice(Box::new(t), *m))
            }
            TypeExpr::Const(e) => err(e.pos, "an integer cannot be used as a type here"),
            TypeExpr::Generic(name, args, pos) if name != "Result" => {
                let Some(&di) = self.templates.get(name) else {
                    return err(*pos, format!("unknown generic type '{name}'"));
                };
                let (ps, is_struct) =
                    (&self.decls[di].generics, matches!(self.decls[di].kind, DeclKind::Struct { .. }));
                if !is_struct {
                    return err(*pos, format!("'{name}' is a function, not a type"));
                }
                if ps.len() != args.len() {
                    return err(
                        *pos,
                        format!("'{name}' takes {} type argument(s) but {} were given", ps.len(), args.len()),
                    );
                }
                let kinds: Vec<bool> = ps.iter().map(|g| g.is_const).collect();
                let mut norm = Vec::new();
                for (a, is_const) in args.iter().zip(kinds) {
                    let n = self.norm_arg(a)?;
                    if is_const != matches!(n, TypeExpr::Const(_)) {
                        return err(
                            a.pos(),
                            if is_const { "an integer is expected here" } else { "a type is expected here" },
                        );
                    }
                    norm.push(n);
                }
                let iname = inst_name(name, &norm);
                match self.syms.get(&iname) {
                    Some(Sym::Struct(i)) => {
                        let i = *i;
                        self.layout(i)?;
                        Ok(Ty::Struct(i))
                    }
                    _ => {
                        self.needs.push(Need { template: name.clone(), args: norm });
                        Err(Diag::cascade())
                    }
                }
            }
            TypeExpr::Generic(name, args, pos) => {
                if name != "Result" || args.len() != 2 {
                    return err(*pos, "'Result' takes two types: Result<T, E>");
                }
                let t = self.resolve_ty(&args[0])?;
                let e = self.resolve_ty(&args[1])?;
                for (x, a) in [(&t, &args[0]), (&e, &args[1])] {
                    if !(x.is_scalar() || matches!(x, Ty::Ref(..))) {
                        return err(a.pos(), format!("Result can hold a one-cell type (bool, integer, f32, enum, function or reference), not {}", self.tn(x)));
                    }
                }
                Ok(Ty::Result(Box::new(t), Box::new(e)))
            }
            TypeExpr::Fn(params, ret, _) => {
                let mut ps = Vec::new();
                for p in params {
                    let t = self.resolve_ty(p)?;
                    if !t.is_value() {
                        return err(p.pos(), self.not_local_msg(&t, "parameter"));
                    }
                    ps.push(t);
                }
                if ps.iter().map(Ty::cells).sum::<u32>() > 255 {
                    return err(t.pos(), "too many parameters (max 255)");
                }
                let r = match ret {
                    Some(r) => self.ret_ty(&Some((**r).clone()))?.map(Box::new),
                    None => None,
                };
                Ok(Ty::Fn(ps, r))
            }
            TypeExpr::Array(elem, n, pos) => {
                let et = self.resolve_ty(elem)?;
                if matches!(et, Ty::Result(..)) {
                    return err(elem.pos(), "arrays of Result are not allowed");
                }
                let len = self.const_int(n)?;
                if len < 1 {
                    return err(n.pos, "array length must be at least 1");
                }
                // 大きさは u32 で計算し、RAM・ROM の位置（31bit）に収まらなければエラー（DESIGN.md §4.9）
                let size = (self.size_of(&et) as i64).checked_mul(len);
                if len > 0x7FFF_FFFF || size.is_none_or(|z| z > 0x7FFF_FFFF) {
                    return err(*pos, "array is too large (max 2147483647 bytes)");
                }
                Ok(Ty::Arr(Box::new(et), len as u32))
            }
        }
    }

    /// ネイティブ関数の引数・戻り値の型
    fn extern_sig(&mut self, i: usize) -> Res<()> {
        let d = &self.decls[self.externs[i].decl];
        let DeclKind::Extern { params, ret } = &d.kind else { unreachable!() };
        let mut ps = Vec::new();
        let mut strs = Vec::new();
        for p in params {
            let t = self.resolve_ty(&p.ty)?;
            let ok = match &t {
                Ty::Slice(el, _) => el.is_scalar() && !matches!(**el, Ty::Fn(..)),
                // 関数の値は u16 の関数番号として渡す（イベントのハンドラ。DESIGN.md §10.11）
                Ty::Fn(..) => true,
                t => t.is_scalar(),
            };
            if !ok {
                return err(p.ty.pos(), format!("parameter type {} is not allowed for a native function", self.tn(&t)));
            }
            ps.push(t);
            strs.push(matches!(&p.ty, TypeExpr::Named(n, _) if n == "str"));
        }
        // 上限はセルの数（スライスは 2 セル。DESIGN.md §4.7）
        if ps.iter().map(Ty::cells).sum::<u32>() > 8 {
            return err(d.pos, format!("native function '{}' has more than 8 parameter cells", d.name));
        }
        let r = self.ret_ty(ret)?;
        if let (Some(Ty::Ref(..)), Some(rt)) = (&r, ret) {
            return err(rt.pos(), "a native function cannot return a reference");
        }
        if let (Some(Ty::Fn(..)), Some(rt)) = (&r, ret) {
            return err(rt.pos(), "a native function cannot return a function value");
        }
        if let (Some(Ty::Slice(..) | Ty::Result(..)), Some(rt)) = (&r, ret) {
            return err(rt.pos(), "a native function cannot return a slice, str or Result (a native returns one cell)");
        }
        self.externs[i].params = ps;
        self.externs[i].strs = strs;
        self.externs[i].ret = r;
        Ok(())
    }

    /// 関数の引数・戻り値の型（初めて要ったときに解決する）。エラーなら覚えておき、2 回目からは出さないエラーにする
    fn func_sig(&mut self, i: usize) -> Res<()> {
        if self.funcs[i].sig == 3 {
            return Err(Diag::cascade());
        }
        let r = self.func_sig_inner(i);
        if r.is_err() {
            self.funcs[i].sig = 3;
            self.bad_names.insert(self.decls[self.funcs[i].decl].name.clone());
        }
        r
    }

    fn func_sig_inner(&mut self, i: usize) -> Res<()> {
        let d = &self.decls[self.funcs[i].decl];
        match self.funcs[i].sig {
            2 => return Ok(()),
            1 => return err(d.pos, format!("the type of function '{}' depends on itself", d.name)),
            _ => {}
        }
        self.funcs[i].sig = 1;
        let DeclKind::Fn { params, ret, .. } = &d.kind else { unreachable!() };
        let mut ps = Vec::new();
        for p in params {
            let t = self.resolve_ty(&p.ty)?;
            if !t.is_value() {
                return err(p.ty.pos(), self.not_local_msg(&t, "parameter"));
            }
            ps.push(t);
        }
        if ps.iter().map(Ty::cells).sum::<u32>() > 255 {
            return err(d.pos, "too many parameters (max 255)");
        }
        let r = self.ret_ty(ret)?;
        self.funcs[i].params = ps;
        self.funcs[i].ret = r;
        self.funcs[i].sig = 2;
        Ok(())
    }

    /// 1 セルの参照（空にあたる値がない）を含む型か。含む変数は初期値が必須（DESIGN.md §10.13）
    fn has_ref(&mut self, t: &Ty) -> bool {
        match t {
            Ty::Ref(..) => true,
            Ty::Arr(e, _) => self.has_ref(e),
            Ty::Struct(i) => {
                if self.layout(*i).is_err() {
                    return false;
                }
                let tys: Vec<Ty> = self.structs[*i].fields.iter().map(|f| f.1.clone()).collect();
                tys.iter().any(|f| self.has_ref(f))
            }
            _ => false,
        }
    }

    /// 型の引数を正規の書き方にする：整数（定数の名前を含む）は Const、型は名前のある形
    fn norm_arg(&mut self, a: &TypeExpr) -> Res<TypeExpr> {
        match a {
            TypeExpr::Const(e) => Ok(const_arg(self.const_int(e)? as u64, e.pos)),
            TypeExpr::Named(n, pos) if matches!(self.syms.get(n), Some(Sym::Const(_))) => {
                let e = Expr { kind: ExprKind::Ident(n.clone()), pos: *pos };
                Ok(const_arg(self.const_int(&e)? as u64, *pos))
            }
            t => {
                let ty = self.resolve_ty(t)?;
                Ok(self.ty_to_te(&ty, t.pos()))
            }
        }
    }

    /// 型を、型の引数の正規の書き方（TypeExpr）にする。具体化した構造体は、雛形の名前と引数の形（Generic）にする
    fn ty_to_te(&self, t: &Ty, pos: Pos) -> TypeExpr {
        let named = |s: &str| TypeExpr::Named(s.to_string(), pos);
        match t {
            Ty::Bool => named("bool"),
            Ty::I8 => named("i8"),
            Ty::U8 => named("u8"),
            Ty::I16 => named("i16"),
            Ty::U16 => named("u16"),
            Ty::I32 => named("i32"),
            Ty::U32 => named("u32"),
            Ty::F32 => named("f32"),
            t if *t == Ty::Slice(Box::new(Ty::U8), false) => named("str"),
            Ty::Arr(e, n) => TypeExpr::Array(
                Box::new(self.ty_to_te(e, pos)),
                Box::new(Expr { kind: ExprKind::Int(*n as u64), pos }),
                pos,
            ),
            Ty::Struct(i) => {
                let d = &self.decls[self.structs[*i].decl];
                match &d.inst {
                    Some((t, args)) => TypeExpr::Generic(t.clone(), args.clone(), pos),
                    None => named(&d.name),
                }
            }
            Ty::Enum(i, _) => named(&self.decls[self.enums[*i].decl].name),
            Ty::Ref(x, m) => TypeExpr::Ref(Box::new(self.ty_to_te(x, pos)), *m, pos),
            Ty::Slice(x, m) => TypeExpr::Slice(Box::new(self.ty_to_te(x, pos)), *m, pos),
            Ty::Fn(ps, r) => TypeExpr::Fn(
                ps.iter().map(|p| self.ty_to_te(p, pos)).collect(),
                r.as_ref().map(|r| Box::new(self.ty_to_te(r, pos))),
                pos,
            ),
            Ty::Result(a, b) => {
                TypeExpr::Generic("Result".into(), vec![self.ty_to_te(a, pos), self.ty_to_te(b, pos)], pos)
            }
        }
    }

    /// task は呼び出し・関数の値にできない（ホストが pps_task_run で動かす）
    fn not_task(&self, i: usize, pos: Pos) -> Res<()> {
        let d = &self.decls[self.funcs[i].decl];
        if matches!(d.kind, DeclKind::Fn { task: true, .. }) {
            return err(
                pos,
                format!("'{}' is a task: it cannot be called or used as a value (the host runs it)", d.name),
            );
        }
        Ok(())
    }

    /// ジェネリクスの関数の呼び出し：引数の型から型の引数を決め、具体化した関数の呼び出しにする（DESIGN.md §10.13）
    fn call_generic(
        &mut self,
        di: usize,
        n: &str,
        args: &[Expr],
        pos: Pos,
        hint: Option<&Ty>,
    ) -> Res<(TE, Option<Ty>)> {
        let d = &self.decls[di];
        let DeclKind::Fn { params, .. } = &d.kind else { return err(pos, format!("'{n}' is a type, not a function")) };
        let (params, generics) = (params.clone(), d.generics.clone());
        if args.len() != params.len() {
            return err(
                pos,
                format!("function '{n}' takes {} argument(s) but {} were given", params.len(), args.len()),
            );
        }
        let mut binds: HashMap<String, TypeExpr> = HashMap::new();
        // 整数のリテラルは最後に回す（ほかの引数で決まる型に合わせるため。決まらなければ i32）
        let is_lit = |e: &Expr| matches!(&e.kind, ExprKind::Int(_) | ExprKind::Unary(UnOp::Neg, _));
        let mut order: Vec<usize> = (0..args.len()).filter(|&k| !is_lit(&args[k])).collect();
        order.extend((0..args.len()).filter(|&k| is_lit(&args[k])));
        for k in order {
            let (a, p) = (&args[k], &params[k]);
            // 裸の型パラメーターで、もう決まっているなら、その型を文脈にする（整数のリテラルの型を合わせるため）
            let want = match &p.ty {
                TypeExpr::Named(t, _) => binds.get(t).cloned().and_then(|b| self.resolve_ty(&b).ok()),
                _ => None,
            };
            let (_, ty) = self.check(a, want.as_ref())?;
            let te = self.ty_to_te(&ty, a.pos);
            if !unify(&p.ty, &te, &generics, &mut binds) {
                // 裸の型パラメーターがすでに決まっていれば、その型を添える
                if let Some(bound) = want.as_ref() {
                    return err(
                        a.pos,
                        format!(
                            "mismatched types for a type parameter of '{n}': expected {} (from an earlier argument), found {}",
                            self.tn(bound),
                            self.tn(&ty)
                        ),
                    );
                }
                return err(a.pos, format!("mismatched types for a type parameter of '{n}': found {}", self.tn(&ty)));
            }
        }
        let mut norm = Vec::new();
        for g in &generics {
            match binds.get(&g.name) {
                Some(b) => norm.push(b.clone()),
                None => return err(pos, format!("cannot infer the type parameter '{}' of '{n}'", g.name)),
            }
        }
        let iname = inst_name(n, &norm);
        if matches!(self.syms.get(&iname), Some(Sym::Func(_))) {
            return self.call(&iname, args, pos, hint);
        }
        self.needs.push(Need { template: n.to_string(), args: norm });
        Err(Diag::cascade())
    }

    fn size_of(&self, t: &Ty) -> u32 {
        match t {
            Ty::Arr(e, n) => self.size_of(e) * n,
            Ty::Struct(i) => self.structs[*i].size,
            // スライス・str はメモリ上で ref u32、要素数 u32 の順（DESIGN.md §4.8）
            Ty::Slice(..) => 8,
            _ => t.scalar_size(),
        }
    }

    fn align_of(&self, t: &Ty) -> u32 {
        match t {
            Ty::Arr(e, _) => self.align_of(e),
            Ty::Struct(i) => self.structs[*i].align,
            Ty::Slice(..) => 4,
            _ => t.scalar_size(),
        }
    }

    /// 構造体レイアウト（DESIGN.md §4.2）
    /// 構造体のレイアウト。エラーなら覚えておき、2 回目からは出さないエラーにする
    fn layout(&mut self, i: usize) -> Res<()> {
        if self.structs[i].state == 3 {
            return Err(Diag::cascade());
        }
        let r = self.layout_inner(i);
        if r.is_err() {
            self.structs[i].state = 3;
            self.bad_names.insert(self.decls[self.structs[i].decl].name.clone());
        }
        r
    }

    fn layout_inner(&mut self, i: usize) -> Res<()> {
        let d = &self.decls[self.structs[i].decl];
        match self.structs[i].state {
            2 => return Ok(()),
            1 => return err(d.pos, format!("struct '{}' contains itself", d.name)),
            _ => {}
        }
        self.structs[i].state = 1;
        let DeclKind::Struct { fields } = &d.kind else { unreachable!() };
        if fields.is_empty() {
            return err(d.pos, format!("struct '{}' has no fields", d.name));
        }
        let mut out: Vec<(String, Ty, u32)> = Vec::new();
        let (mut off, mut align) = (0u32, 1u32);
        for f in fields {
            if out.iter().any(|(n, _, _)| *n == f.name) {
                return err(f.pos, format!("duplicate field '{}'", f.name));
            }
            let t = self.resolve_ty(&f.ty)?;
            if matches!(t, Ty::Result(..)) {
                return err(
                    f.ty.pos(),
                    "fields cannot be Result (use it as a local variable, parameter or return value)",
                );
            }
            let a = self.align_of(&t);
            off = off.div_ceil(a) * a;
            out.push((f.name.clone(), t.clone(), off));
            off += self.size_of(&t);
            align = align.max(a);
            if off > 0x7FFF_FFFF {
                return err(d.pos, format!("struct '{}' is too large (max 2147483647 bytes)", d.name));
            }
        }
        let s = &mut self.structs[i];
        s.fields = out;
        s.size = off.div_ceil(align) * align;
        s.align = align;
        s.state = 2;
        Ok(())
    }

    fn enum_ty(&self, i: usize) -> Ty {
        Ty::Enum(i, Box::new(self.enums[i].repr.clone()))
    }

    /// enum の値（DESIGN.md §4.7）：省略すると直前 + 1（最初は 0）、明示するなら定数式
    fn enum_vals(&mut self, i: usize) -> Res<()> {
        if self.enums[i].state == 3 {
            return Err(Diag::cascade());
        }
        let r = self.enum_vals_inner(i);
        if r.is_err() {
            self.enums[i].state = 3;
            self.bad_names.insert(self.decls[self.enums[i].decl].name.clone());
        }
        r
    }

    fn enum_vals_inner(&mut self, i: usize) -> Res<()> {
        let d = &self.decls[self.enums[i].decl];
        match self.enums[i].state {
            2 => return Ok(()),
            1 => return err(d.pos, format!("the values of enum '{}' depend on themselves", d.name)),
            _ => {}
        }
        self.enums[i].state = 1;
        let DeclKind::Enum { variants, .. } = &d.kind else { unreachable!() };
        if variants.is_empty() {
            return err(d.pos, format!("enum '{}' has no values", d.name));
        }
        let repr = self.enums[i].repr.clone();
        let (lo, hi) = repr.range();
        let mut out: Vec<(String, u32)> = Vec::new();
        let mut next = 0i64;
        for (name, pos, v) in variants {
            if out.iter().any(|(n, _)| n == name) {
                return err(*pos, format!("duplicate value name '{name}'"));
            }
            let (v, vpos) = match v {
                Some(e) => (self.const_int(e)?, e.pos),
                None => (next, *pos),
            };
            if v < lo || v > hi {
                return err(vpos, format!("value {v} of '{name}' does not fit in {}", self.tn(&repr)));
            }
            out.push((name.clone(), normalize(&repr, v as u32)));
            next = v + 1;
        }
        let e = &mut self.enums[i];
        e.vals = out;
        e.state = 2;
        Ok(())
    }

    // ---- 定数 ----

    /// 定数の値。エラーなら覚えておき、2 回目からは出さないエラーにする
    fn const_val(&mut self, i: usize) -> Res<CVal> {
        let r = self.const_val_inner(i);
        if r.is_err() {
            self.consts[i].state = CState::Failed;
            self.bad_names.insert(self.decls[self.consts[i].decl].name.clone());
        }
        r
    }

    fn const_val_inner(&mut self, i: usize) -> Res<CVal> {
        let d = &self.decls[self.consts[i].decl];
        match &self.consts[i].state {
            CState::Done(v) => return Ok(v.clone()),
            CState::Busy => return err(d.pos, format!("constant '{}' depends on itself", d.name)),
            CState::Failed => return Err(Diag::cascade()),
            CState::Todo => {}
        }
        self.consts[i].state = CState::Busy;
        let DeclKind::Const { ty, init } = &d.kind else { unreachable!() };
        let v = if let Some(t) = ty {
            let t = self.resolve_ty(t)?;
            if t.is_aggregate() {
                // ROM に置く定数の表（DESIGN.md §4.7）
                let bytes = self.lit_const_bytes(init, &t)?;
                let off = self.rom_table(&bytes, d.pos)?;
                let v = CVal::Rom(t, 0x8000_0000 | off);
                self.consts[i].state = CState::Done(v.clone());
                return Ok(v);
            }
            if let Ty::Slice(..) = t {
                let (te, vt) = self.check_const_te(init, Some(&t))?;
                let te = self.conv(&t, te, &vt, init.pos)?;
                self.const_pair(te, t, init.pos)?
            } else {
                if !t.is_scalar() {
                    return err(d.pos, "a constant must have type bool, an integer type, f32, a slice or str");
                }
                let (v, vt) = self.check_const(init, Some(&t))?;
                self.expect_ty(&t, &vt, init.pos)?;
                CVal::Typed(t, v)
            }
        } else if self.is_untyped(init)? {
            CVal::Untyped(self.eval_untyped(init)?)
        } else {
            let (te, t) = self.check_const_te(init, None)?;
            match t {
                Ty::Slice(..) => self.const_pair(te, t, init.pos)?,
                _ => match te {
                    TE::Const(v) => CVal::Typed(t, v),
                    _ => return err(init.pos, "expected a constant expression"),
                },
            }
        };
        self.consts[i].state = CState::Done(v.clone());
        Ok(v)
    }

    fn check_const(&mut self, e: &Expr, hint: Option<&Ty>) -> Res<(u32, Ty)> {
        let (te, t) = self.check_const_te(e, hint)?;
        match te {
            TE::Const(v) => Ok((v, t)),
            _ => err(e.pos, "expected a constant expression"),
        }
    }

    fn check_const_te(&mut self, e: &Expr, hint: Option<&Ty>) -> Res<(TE, Ty)> {
        let saved = self.const_ctx;
        self.const_ctx = true;
        let r = self.check(e, hint);
        self.const_ctx = saved;
        r
    }

    /// スライス・str の const の値（ref と要素数がどちらも定数であること）
    fn const_pair(&self, te: TE, t: Ty, pos: Pos) -> Res<CVal> {
        if let TE::Pair(a, b) = &te {
            if let (Some(a), Some(b)) = (const_cell(a), const_cell(b)) {
                return Ok(CVal::Pair(t, a, b));
            }
        }
        err(
            pos,
            "expected a constant expression (a string literal, or a range of a constant table with constant bounds)",
        )
    }

    /// 配列の長さなどの整数定数
    fn const_int(&mut self, e: &Expr) -> Res<i64> {
        if self.is_untyped(e)? {
            return self.eval_untyped(e);
        }
        let (v, t) = self.check_const(e, None)?;
        if !t.is_int() {
            return err(e.pos, format!("expected an integer constant, found {}", self.tn(&t)));
        }
        Ok(cell_value(&t, v))
    }

    /// 型の付いていない整数定数の式か（リテラルと、型を省略した整数 const の組み合わせ）
    fn is_untyped(&mut self, e: &Expr) -> Res<bool> {
        Ok(match &e.kind {
            ExprKind::Int(_) => true,
            ExprKind::Paren(x) | ExprKind::Unary(UnOp::Neg | UnOp::BitNot, x) => self.is_untyped(x)?,
            ExprKind::Binary(o, a, b) if !o.is_cmp() && !o.is_logic() => self.is_untyped(a)? && self.is_untyped(b)?,
            ExprKind::Ident(n) => match self.lookup_at(n, e.pos) {
                Some(Found::Sym(Sym::Const(i))) => matches!(self.const_val(i)?, CVal::Untyped(_)),
                _ => false,
            },
            ExprKind::Field(b, f) => f == "len" && (str_lit_of(b).is_some() || self.static_arr_len(b)?.is_some()),
            _ => false,
        })
    }

    /// `a.len` の a が長さの決まった配列なら、その長さ（式は評価しない）
    fn static_arr_len(&mut self, e: &Expr) -> Res<Option<u32>> {
        Ok(match self.static_place_ty(e)? {
            Some(Ty::Arr(_, n)) => Some(n),
            _ => None,
        })
    }

    /// 集約型の位置の式の型（添字の式は検査も評価もしない）
    fn static_place_ty(&mut self, e: &Expr) -> Res<Option<Ty>> {
        Ok(match &e.kind {
            ExprKind::Paren(x) => self.static_place_ty(x)?,
            ExprKind::Ident(n) => {
                let t = match self.lookup_at(n, e.pos) {
                    Some(Found::Local(_, t) | Found::Frame(_, t)) => Some(t),
                    Some(Found::Sym(Sym::Global(i))) => self.globals[i].ty.clone(),
                    Some(Found::Sym(Sym::Const(i))) => match self.const_val(i)? {
                        CVal::Rom(t, _) => Some(t),
                        _ => None,
                    },
                    _ => None,
                };
                match t {
                    // 参照はその先の型（スライスは添字の先の型を引くためにそのまま返す）
                    Some(Ty::Ref(t, _)) => Some(*t),
                    Some(t) if t.is_aggregate() || matches!(t, Ty::Slice(..)) => Some(t),
                    _ => None,
                }
            }
            ExprKind::Index(b, _) => match self.static_place_ty(b)? {
                Some(Ty::Arr(el, _) | Ty::Slice(el, _)) => Some(*el),
                _ => None,
            },
            ExprKind::Field(b, f) => match self.static_place_ty(b)? {
                Some(Ty::Struct(si)) => {
                    self.structs[si].fields.iter().find(|(n, _, _)| n == f).map(|(_, t, _)| t.clone())
                }
                _ => None,
            },
            _ => None,
        })
    }

    /// ROM に表を置く（4 バイト境界。同じ内容がもうあればそれを使う）
    fn rom_table(&mut self, bytes: &[u8], pos: Pos) -> Res<u32> {
        let n = bytes.len();
        let mut o = 0;
        while o + n <= self.rom.len() {
            if &self.rom[o..o + n] == bytes {
                return Ok(o as u32);
            }
            o += 4;
        }
        while !self.rom.len().is_multiple_of(4) {
            self.rom.push(0);
        }
        let off = self.rom.len();
        if off + n > 0x7FFF_FFFF {
            return err(pos, "constant tables and string literals use more than 2GB of ROM");
        }
        self.rom.extend_from_slice(bytes);
        Ok(off as u32)
    }

    /// リテラルを型 ty に合わせて検査し、スカラーごとに平らにする（DESIGN.md §4.7）
    fn lit_flat(&mut self, e: &Expr, ty: &Ty, off: u32, out: &mut Vec<LitEnt>) -> Res<()> {
        match (&e.kind, ty) {
            (ExprKind::Paren(x), _) => self.lit_flat(x, ty, off, out),
            (ExprKind::ArrayLit(es), Ty::Arr(el, n)) => {
                if es.len() != *n as usize {
                    return err(
                        e.pos,
                        format!("this array literal has {} elements, but type {} needs {n}", es.len(), self.tn(ty)),
                    );
                }
                let size = self.size_of(el);
                for (k, x) in es.iter().enumerate() {
                    self.lit_flat(x, el, off + k as u32 * size, out)?;
                }
                Ok(())
            }
            (ExprKind::ArrayRep(x, cnt), Ty::Arr(el, n)) => {
                let c = self.const_int(cnt)?;
                if c != *n as i64 {
                    return err(
                        cnt.pos,
                        format!("this array literal has {c} elements, but type {} needs {n}", self.tn(ty)),
                    );
                }
                let size = self.size_of(el);
                let start = out.len();
                self.lit_flat(x, el, off, out)?;
                let first: Vec<LitEnt> = out[start..].to_vec();
                for k in 1..*n {
                    for (o, t, v, p) in &first {
                        match v {
                            LitV::Te(TE::Const(c)) => out.push((o + k * size, t.clone(), LitV::Te(TE::Const(*c)), *p)),
                            // 2 セルのスライスは 2 つの u32 として写す
                            _ if matches!(t, Ty::Slice(..)) => {
                                out.push((o + k * size, Ty::U32, LitV::Copy(*o), *p));
                                out.push((o + 4 + k * size, Ty::U32, LitV::Copy(o + 4), *p));
                            }
                            _ => out.push((o + k * size, t.clone(), LitV::Copy(*o), *p)),
                        }
                    }
                }
                Ok(())
            }
            (ExprKind::StructLit(name, fs), Ty::Struct(si)) => {
                match self.syms.get(name) {
                    Some(Sym::Struct(j)) if j == si => {}
                    Some(Sym::Struct(_)) => {
                        return err(e.pos, format!("mismatched types: expected {}, found {name}", self.tn(ty)));
                    }
                    _ => return err(e.pos, format!("'{name}' is not a struct")),
                }
                self.note_sym(name, e.pos, Sym::Struct(*si));
                for (f, fpos, _) in fs {
                    self.note_field(*si, f, *fpos, false);
                }
                let fields = self.structs[*si].fields.clone();
                for (k, (f, fpos, _)) in fs.iter().enumerate() {
                    if !fields.iter().any(|(n, _, _)| n == f) {
                        return err(*fpos, format!("struct {name} has no field '{f}'"));
                    }
                    if fs[..k].iter().any(|(g, _, _)| g == f) {
                        return err(*fpos, format!("field '{f}' is given more than once"));
                    }
                }
                if let Some((f, _, _)) = fields.iter().find(|(n, _, _)| !fs.iter().any(|(g, _, _)| g == n)) {
                    return err(e.pos, format!("missing field '{f}' in this {name} literal"));
                }
                for (f, _, x) in fs {
                    let (_, ft, foff) = fields.iter().find(|(n, _, _)| n == f).unwrap();
                    self.lit_flat(x, ft, off + foff, out)?;
                }
                Ok(())
            }
            (ExprKind::ArrayLit(_) | ExprKind::ArrayRep(..), _) => {
                err(e.pos, format!("mismatched types: expected {}, found an array literal", self.tn(ty)))
            }
            (ExprKind::StructLit(name, _), _) => {
                err(e.pos, format!("mismatched types: expected {}, found {name}", self.tn(ty)))
            }
            (_, Ty::Arr(..) | Ty::Struct(_)) => {
                err(e.pos, format!("an element of type {} must be written as a literal here", self.tn(ty)))
            }
            (_, Ty::Slice(..)) => {
                // スライス・str の要素・フィールド：ref と要素数の 2 つの u32（DESIGN.md §4.8）。静的な値だけ（§4.9）
                let (te, t) = self.check(e, Some(ty))?;
                let te = self.conv(ty, te, &t, e.pos)?;
                if !self.const_ctx {
                    self.check_static(&te, expr_start(e))?;
                }
                match te {
                    TE::Pair(r, n) => {
                        let c = |x: TE| match const_cell(&x) {
                            Some(v) => TE::Const(v),
                            None => x,
                        };
                        out.push((off, Ty::U32, LitV::Te(c(*r)), e.pos));
                        out.push((off + 4, Ty::U32, LitV::Te(c(*n)), e.pos));
                    }
                    te => out.push((off, ty.clone(), LitV::Te(te), e.pos)),
                }
                Ok(())
            }
            _ => {
                let (te, t) = self.check(e, Some(ty))?;
                let te = if matches!(ty, Ty::Ref(..)) {
                    // 参照のフィールド・要素：静的な参照だけ（DESIGN.md §4.9・§10.13）
                    let te = self.conv(ty, te, &t, e.pos)?;
                    if !self.const_ctx {
                        self.check_static(&te, expr_start(e))?;
                    }
                    te
                } else {
                    self.expect_ty(ty, &t, e.pos)?;
                    te
                };
                out.push((off, ty.clone(), LitV::Te(te), e.pos));
                Ok(())
            }
        }
    }

    /// 定数だけのリテラルのバイト列（RAM・ROM と同じリトルエンディアン）。定数でなければ None
    fn lit_bytes(&self, ents: &[LitEnt], ty: &Ty) -> Option<Vec<u8>> {
        let mut b = vec![0u8; self.size_of(ty) as usize];
        for (o, t, v, _) in ents {
            let LitV::Te(TE::Const(c)) = v else { return None };
            let n = t.scalar_size() as usize;
            b[*o as usize..*o as usize + n].copy_from_slice(&c.to_le_bytes()[..n]);
        }
        Some(b)
    }

    /// 集約型の const の初期値（要素はすべて定数式）
    fn lit_const_bytes(&mut self, e: &Expr, ty: &Ty) -> Res<Vec<u8>> {
        if !is_lit(e) {
            return err(e.pos, format!("a constant of type {} needs an array or struct literal", self.tn(ty)));
        }
        let saved = self.const_ctx;
        self.const_ctx = true;
        let mut ents = Vec::new();
        let r = self.lit_flat(e, ty, 0, &mut ents);
        self.const_ctx = saved;
        r?;
        if let Some((_, _, _, p)) = ents.iter().find(|x| !matches!(x.2, LitV::Te(TE::Const(_)) | LitV::Copy(_))) {
            return err(*p, "expected a constant expression");
        }
        Ok(self.lit_bytes(&ents, ty).unwrap())
    }

    /// 集約型の場所 dst に value（リテラルか、同じ型の集約型の場所）を書く。
    /// init は __init の中（RAM は 0 で始まるので、0 だけの像は書かない）
    fn store_agg(&mut self, dst: &Place, ty: &Ty, value: &Expr, init: bool) -> Res<()> {
        let size = self.size_of(ty);
        if !is_lit(value) {
            let mut v = value;
            while let ExprKind::Paren(x) = &v.kind {
                v = x;
            }
            if matches!(v.kind, ExprKind::Ident(_) | ExprKind::Call(..) | ExprKind::CallV(..))
                && self.ref_place(v)?.is_some()
            {
                return err(value.pos, "to copy what a reference points to, write '*' before it");
            }
            // 丸ごとのコピー（読み出し元は ROM の表でもよい）
            let (src, st) = match self.place(value) {
                Ok(r) => r,
                Err(e) if matches!(v.kind, ExprKind::Deref(_)) => return Err(e),
                Err(_) => return err(value.pos, "expected an array or struct variable or literal"),
            };
            self.expect_ty(ty, &st, value.pos)?;
            self.gen_addr_full(dst);
            self.gen_addr_full(&src);
            self.mcopy(size);
            return Ok(());
        }
        let mut ents = Vec::new();
        self.lit_flat(value, ty, 0, &mut ents)?;
        // 要素がすべて定数なら ROM の像から MCOPY（DESIGN.md §4.7）：初期値はいつも（0 だけなら書かない）、
        // 代入はスカラーが 5 個以上のとき
        if let Some(bytes) = self.lit_bytes(&ents, ty) {
            if init && bytes.iter().all(|&b| b == 0) {
                return Ok(());
            }
            if init || ents.len() >= 5 {
                let off = self.rom_table(&bytes, value.pos)?;
                self.gen_addr_full(dst);
                self.push_base(0x8000_0000 | off, false);
                self.mcopy(size);
                return Ok(());
            }
        }
        self.store_ents(dst, &ents, init);
        Ok(())
    }

    /// 平らにしたリテラル ents を集約型の場所 dst に要素・フィールドごとに書く。
    /// init なら 0 の要素は書かない（場所が 0 で始まるとき）
    fn store_ents(&mut self, dst: &Place, ents: &[LitEnt], init: bool) {
        // 番地に添字があれば先に 1 回だけ計算して一時ローカルに置く
        let dynamic = matches!(dst.base, Base::Dyn(_))
            || dst.steps.iter().any(|s| matches!(s, Step::Index(..) | Step::IndexV(..)));
        let tmp = if dynamic {
            self.gen_addr_full(dst);
            let (_, t) = self.spill_top();
            t
        } else {
            None
        };
        let at = |this: &mut Self, o: u32| -> u32 {
            match tmp {
                Some(t) => {
                    this.em().ldl(t);
                    if o > 255 {
                        this.add_const(o);
                        0
                    } else {
                        o
                    }
                }
                None => {
                    let mut p = dst.clone();
                    p.steps.push(Step::Off(o));
                    this.gen_addr(&p)
                }
            }
        };
        for (o, t, v, _) in ents {
            if init && matches!(v, LitV::Te(TE::Const(0))) {
                continue;
            }
            if let (Ty::Slice(..), LitV::Te(te)) = (t, v) {
                // 2 セルの値（呼び出しの結果など）：先に計算して一時ローカルに置き、2 つの u32 として書く
                self.gen(te);
                let (n, tn) = self.spill_top();
                let (r, tr) = self.spill_top();
                for (k, x) in [(0, &r), (4, &n)] {
                    let so = at(self, o + k);
                    self.gen(x);
                    self.em().imm(op::ST32, so as i64);
                }
                self.free_temp(tr);
                self.free_temp(tn);
                continue;
            }
            let so = at(self, *o);
            match v {
                LitV::Te(te) => self.gen(te),
                LitV::Copy(src) => {
                    let lo = at(self, *src);
                    self.em().imm(t.load_op(), lo as i64);
                }
            }
            self.em().imm(t.store_op(), so as i64);
        }
        self.free_temp(tmp);
    }

    fn eval_untyped(&mut self, e: &Expr) -> Res<i64> {
        let over = || Diag::new(e.pos, "integer constant expression overflows");
        Ok(match &e.kind {
            ExprKind::Int(v) => *v as i64,
            ExprKind::Paren(x) => self.eval_untyped(x)?,
            ExprKind::Unary(UnOp::Neg, x) => self.eval_untyped(x)?.checked_neg().ok_or_else(over)?,
            ExprKind::Unary(UnOp::BitNot, x) => !self.eval_untyped(x)?,
            ExprKind::Ident(n) => match self.lookup_at(n, e.pos) {
                Some(Found::Sym(Sym::Const(i))) => match self.const_val(i)? {
                    CVal::Untyped(v) => v,
                    CVal::Typed(..) | CVal::Rom(..) | CVal::Pair(..) => unreachable!(),
                },
                _ => unreachable!(),
            },
            ExprKind::Field(b, _) => match str_lit_of(b) {
                Some(s) => s.len() as i64,
                None => self.static_arr_len(b)?.unwrap() as i64,
            },
            ExprKind::Binary(o, a, b) => {
                let (x, y) = (self.eval_untyped(a)? as i128, self.eval_untyped(b)? as i128);
                let r = match o {
                    BinOp::Add => x + y,
                    BinOp::Sub => x - y,
                    BinOp::Mul => x * y,
                    BinOp::Div | BinOp::Rem if y == 0 => return err(e.pos, "division by zero"),
                    BinOp::Div => x / y,
                    BinOp::Rem => x % y,
                    BinOp::And => x & y,
                    BinOp::Or => x | y,
                    BinOp::Xor => x ^ y,
                    BinOp::Shl | BinOp::Shr if !(0..64).contains(&y) => {
                        return err(e.pos, format!("shift amount {y} is out of range"))
                    }
                    BinOp::Shl => x << y,
                    BinOp::Shr => x >> y,
                    _ => unreachable!(),
                };
                i64::try_from(r).map_err(|_| over())?
            }
            _ => unreachable!(),
        })
    }

    fn int_const(&self, t: &Ty, v: i64, pos: Pos) -> Res<u32> {
        let (lo, hi) = t.range();
        if v < lo || v > hi {
            return err(pos, format!("integer constant {v} is out of range for type {}", self.tn(t)));
        }
        Ok(v as u32)
    }

    // ---- 名前 ----

    fn lookup(&self, n: &str) -> Option<Found> {
        if !self.const_ctx {
            if let Some(fx) = &self.fx {
                for s in fx.scopes.iter().rev() {
                    if let Some(l) = s.iter().find(|l| l.name == n) {
                        return Some(match l.frame {
                            Some(off) => Found::Frame(off, l.ty.clone()),
                            None => Found::Local(l.slot, l.ty.clone()),
                        });
                    }
                }
            }
        }
        let s = self.syms.get(n).copied();
        // 1 回目：使ったグローバル変数・const を記録する（使われないものを 2 回目に外すため）
        if self.fmap.is_none() {
            let item = match s {
                Some(Sym::Global(i)) => Some(Item::Global(i)),
                Some(Sym::Const(i)) => Some(Item::Const(i)),
                _ => None,
            };
            if let Some(it) = item {
                if self.const_ctx || self.cur_fn.is_none() {
                    self.root_items.borrow_mut().push(it);
                } else {
                    self.item_uses.borrow_mut().push(it);
                }
            }
        }
        s.map(Found::Sym)
    }

    // ---- 言語サーバー用の記録（DESIGN.md §5.1）----

    /// 名前を引き、使った位置を記録する
    /// 綴りの近い名前があれば ` (did you mean 'x'?)` を返す（ローカル・グローバル・関数など。距離が近いものだけ）
    fn suggest(&self, n: &str) -> String {
        let mut best: Option<(usize, String)> = None;
        let mut cand = |c: &str| {
            if n.chars().count() < 3 || c == n || c.starts_with("pps_") {
                return;
            }
            let d = edit_distance(n, c);
            // 同じ距離なら名前の順で先のものにする（syms は HashMap なので、見た順に任せると実行ごとに変わる）
            if d <= (n.chars().count() / 3).max(1) && best.as_ref().is_none_or(|(bd, bc)| (d, c) < (*bd, bc.as_str())) {
                best = Some((d, c.to_string()));
            }
        };
        if !self.const_ctx {
            if let Some(fx) = &self.fx {
                for l in fx.scopes.iter().flatten() {
                    cand(&l.name);
                }
            }
        }
        for k in self.syms.keys() {
            cand(k);
        }
        match best {
            Some((_, c)) => format!(" (did you mean '{c}'?)"),
            None => String::new(),
        }
    }

    fn lookup_at(&self, n: &str, pos: Pos) -> Option<Found> {
        let f = self.lookup(n);
        match &f {
            Some(Found::Local(..) | Found::Frame(..)) => {
                let fx = self.fx.as_ref().unwrap();
                if let Some(l) = fx.scopes.iter().rev().flatten().find(|l| l.name == n) {
                    let what = if l.ro { "for" } else { "var" };
                    self.record(pos, n.len(), l.pos, format!("{what} {n}: {}", self.tn(&l.ty)));
                }
            }
            Some(Found::Sym(sym)) => self.note_sym(n, pos, *sym),
            None => {}
        }
        f
    }

    fn record(&self, pos: Pos, len: usize, def: Pos, info: String) {
        if pos.line == 0 {
            return;
        }
        self.refs.borrow_mut().entry(pos).or_insert(SymRef { pos, len: len as u32, def, info });
    }

    fn note_sym(&self, n: &str, pos: Pos, sym: Sym) {
        let def = self.decls[self.sym_decl(sym)].pos;
        self.record(pos, n.len(), def, self.sym_info(sym));
    }

    /// `.f`（dot なら pos は `.` の位置）または構造体リテラルの `f:`
    fn note_field(&self, si: usize, f: &str, pos: Pos, dot: bool) {
        let DeclKind::Struct { fields } = &self.decls[self.structs[si].decl].kind else { return };
        let Some(fd) = fields.iter().find(|p| p.name == f) else { return };
        let ty = self.structs[si].fields.iter().find(|(n, _, _)| n == f).map(|(_, t, _)| self.tn(t));
        let info = format!("{}.{f}: {}", self.decls[self.structs[si].decl].name, ty.unwrap_or_default());
        self.record(pos, f.len() + dot as usize, fd.pos, info);
    }

    fn note_variant(&self, i: usize, v: &str, pos: Pos) {
        let d = &self.decls[self.enums[i].decl];
        let DeclKind::Enum { variants, .. } = &d.kind else { return };
        let Some((_, vpos, _)) = variants.iter().find(|(n, _, _)| n == v) else { return };
        self.record(pos, v.len() + 1, *vpos, self.variant_info(i, v));
    }

    fn variant_info(&self, i: usize, v: &str) -> String {
        let name = &self.decls[self.enums[i].decl].name;
        match self.enums[i].vals.iter().find(|(n, _)| n == v) {
            Some((_, x)) => format!("{name}.{v} = {}", cell_value(&self.enums[i].repr, *x)),
            None => format!("{name}.{v}"),
        }
    }

    fn sym_decl(&self, sym: Sym) -> usize {
        match sym {
            Sym::Const(i) => self.consts[i].decl,
            Sym::Global(i) => self.globals[i].decl,
            Sym::Struct(i) => self.structs[i].decl,
            Sym::Enum(i) => self.enums[i].decl,
            Sym::Extern(i) => self.externs[i].decl,
            Sym::Func(i) => self.funcs[i].decl,
        }
    }

    fn sym_kind(sym: Sym) -> &'static str {
        match sym {
            Sym::Const(_) => "const",
            Sym::Global(_) => "var",
            Sym::Struct(_) => "struct",
            Sym::Enum(_) => "enum",
            Sym::Extern(_) => "extern",
            Sym::Func(_) => "fn",
        }
    }

    /// ホバーに出す説明（解決済みの範囲で）
    fn sym_info(&self, sym: Sym) -> String {
        let d = &self.decls[self.sym_decl(sym)];
        let n = &d.name;
        let params = |names: &[Param], tys: &[Ty], ret: &Option<Ty>, ok: bool| -> String {
            let ps: Vec<String> = names
                .iter()
                .enumerate()
                .map(|(k, p)| match tys.get(k) {
                    Some(t) if ok => format!("{}: {}", p.name, self.tn(t)),
                    _ => p.name.clone(),
                })
                .collect();
            let r = match ret {
                Some(t) if ok => format!(" -> {}", self.tn(t)),
                _ => String::new(),
            };
            format!("{n}({}){r}", ps.join(", "))
        };
        match sym {
            Sym::Const(i) => match &self.consts[i].state {
                CState::Done(CVal::Untyped(v)) => format!("const {n} = {v}"),
                CState::Done(CVal::Typed(t, v)) if matches!(t, Ty::Fn(..)) => format!("const {n}: {}", self.tn(t)),
                CState::Done(CVal::Typed(t, v)) if *t == Ty::F32 => format!("const {n}: f32 = {}", f32::from_bits(*v)),
                CState::Done(CVal::Typed(t, v)) if *t == Ty::Bool => format!("const {n}: bool = {}", *v != 0),
                CState::Done(CVal::Typed(t, v)) => format!("const {n}: {} = {}", self.tn(t), cell_value(t, *v)),
                CState::Done(CVal::Rom(t, _) | CVal::Pair(t, _, _)) => format!("const {n}: {}", self.tn(t)),
                _ => format!("const {n}"),
            },
            Sym::Global(i) => {
                let ex = if matches!(d.kind, DeclKind::Var { export: true, .. }) { "export " } else { "" };
                match &self.globals[i].ty {
                    Some(t) => format!("{ex}var {n}: {}", self.tn(t)),
                    None => format!("{ex}var {n}"),
                }
            }
            Sym::Struct(i) => {
                let st = &self.structs[i];
                if st.state == 2 {
                    let fs: Vec<String> = st.fields.iter().map(|(f, t, _)| format!("{f}: {}", self.tn(t))).collect();
                    format!("struct {n} {{ {} }}  // {} bytes", fs.join(", "), st.size)
                } else {
                    format!("struct {n}")
                }
            }
            Sym::Enum(i) => {
                let e = &self.enums[i];
                if e.state == 2 {
                    let vs: Vec<String> =
                        e.vals.iter().map(|(v, x)| format!("{v} = {}", cell_value(&e.repr, *x))).collect();
                    format!("enum {n}: {} {{ {} }}", self.tn(&e.repr), vs.join(", "))
                } else {
                    format!("enum {n}")
                }
            }
            Sym::Extern(i) => {
                let DeclKind::Extern { params: ps, ret } = &d.kind else { unreachable!() };
                let x = &self.externs[i];
                let ok = x.params.len() == ps.len();
                let r = if ok { x.ret.clone() } else { None };
                let _ = ret;
                format!("extern fn {}", params(ps, &x.params, &r, ok))
            }
            Sym::Func(i) => {
                let DeclKind::Fn { params: ps, export, .. } = &d.kind else { unreachable!() };
                let f = &self.funcs[i];
                let ex = if *export { "export " } else { "" };
                format!("{ex}fn {}", params(ps, &f.params, &f.ret, f.sig == 2))
            }
        }
    }

    /// 集めた記録と、宣言そのもの（名前・フィールド・enum の値）の記録をまとめる
    fn analysis(&self) -> Analysis {
        let mut names = Vec::new();
        for (n, sym) in &self.syms {
            let d = &self.decls[self.sym_decl(*sym)];
            let info = self.sym_info(*sym);
            self.record(d.pos, n.len(), d.pos, info.clone());
            let mut members = Vec::new();
            match (&d.kind, *sym) {
                (DeclKind::Struct { fields }, Sym::Struct(si)) => {
                    for f in fields {
                        self.note_field(si, &f.name, f.pos, false);
                        let info = self.refs.borrow().get(&f.pos).map_or(String::new(), |r| r.info.clone());
                        members.push((f.name.clone(), info, f.pos));
                    }
                }
                (DeclKind::Enum { variants, .. }, Sym::Enum(ei)) => {
                    for (v, vpos, _) in variants {
                        let info = self.variant_info(ei, v);
                        self.record(*vpos, v.len(), *vpos, info.clone());
                        members.push((v.clone(), info, *vpos));
                    }
                }
                _ => {}
            }
            names.push(TopName { name: n.clone(), kind: Self::sym_kind(*sym), info, pos: d.pos, members });
        }
        names.sort_by_key(|a| a.pos);
        Analysis { refs: self.refs.borrow().values().cloned().collect(), names }
    }

    /// 文字列リテラルを ROM に置き、本体のオフセットを返す（DESIGN.md §4.8：本体のバイト列だけ。
    /// 同じ内容や、すでに置いたもの（表を含む）の一部と同じなら、そこを指す）。s は空でない
    fn intern(&mut self, s: &[u8], pos: Pos) -> Res<u32> {
        if let Some(o) = self.strs.get(s) {
            return Ok(*o);
        }
        let off = match self.rom.windows(s.len()).position(|w| w == s) {
            Some(o) => o,
            None => {
                let o = self.rom.len();
                self.rom.extend_from_slice(s);
                o
            }
        };
        if off + s.len() > 0x7FFF_FFFF {
            return err(pos, "constant tables and string literals use more than 2GB of ROM");
        }
        self.strs.insert(s.to_vec(), off as u32);
        Ok(off as u32)
    }

    /// 文字列リテラルの値（ROM の ref と長さ。空なら ref 0、長さ 0）
    fn str_lit(&mut self, s: &[u8], pos: Pos) -> Res<TE> {
        if s.is_empty() {
            return Ok(TE::Pair(Box::new(TE::Const(0)), Box::new(TE::Const(0))));
        }
        let off = self.intern(s, pos)?;
        Ok(TE::Pair(Box::new(cell_te(0x8000_0000 | off)), Box::new(TE::Const(s.len() as u32))))
    }

    fn native_id(&mut self, e: usize, pos: Pos) -> Res<u8> {
        if let Some(id) = self.externs[e].id {
            return Ok(id);
        }
        if self.natives.len() >= 256 {
            return err(pos, "too many native functions (max 256)");
        }
        let id = self.natives.len() as u8;
        self.natives.push(e);
        self.externs[e].id = Some(id);
        Ok(id)
    }

    // ---- 式の型検査 ----

    /// 値になる式を検査する。hint は文脈の型（整数リテラルの型を決める）。
    fn check(&mut self, e: &Expr, hint: Option<&Ty>) -> Res<(TE, Ty)> {
        if self.is_untyped(e)? {
            let v = self.eval_untyped(e)?;
            let t = match hint {
                Some(t) if t.is_int() => t.clone(),
                _ => Ty::I32,
            };
            return Ok((TE::Const(self.int_const(&t, v, e.pos)?), t));
        }
        match &e.kind {
            ExprKind::Int(_) => unreachable!(),
            ExprKind::Float(f) => Ok((TE::Const(f.to_bits()), Ty::F32)),
            ExprKind::Bool(b) => Ok((TE::Const(*b as u32), Ty::Bool)),
            ExprKind::Str(s) => Ok((self.str_lit(s, e.pos)?, Ty::Slice(Box::new(Ty::U8), false))),
            ExprKind::FStr(_) => err(e.pos, "f\"...\" can only be used as an argument of print, println or format"),
            ExprKind::If(c, a, b) => {
                // if 式（DESIGN.md §4.10）：両方の枝が同じ型。条件が定数なら片方だけ
                let tc = self.cond(c)?;
                let ((ta, t1), (tb, t2)) = self.check_pair(a, b, hint)?;
                if t1 != t2 {
                    return err(
                        b.pos,
                        format!("'if' expression branches have different types: {} and {}", self.tn(&t1), self.tn(&t2)),
                    );
                }
                if !t1.is_value() {
                    return err(e.pos, format!("an 'if' expression cannot produce a value of type {}", self.tn(&t1)));
                }
                Ok(match tc {
                    TE::Const(0) => (tb, t1),
                    TE::Const(_) => (ta, t1),
                    c => (TE::Select(Box::new(c), Box::new(ta), Box::new(tb)), t1),
                })
            }
            ExprKind::Paren(x) => self.check(x, hint),
            ExprKind::Ident(n) => match self.lookup_at(n, e.pos) {
                None => err(e.pos, format!("unknown name '{n}'{}", self.suggest(n))),
                Some(Found::Local(s, t @ (Ty::Slice(..) | Ty::Result(..)))) => {
                    Ok((TE::Pair(Box::new(TE::Local(s)), Box::new(TE::Local(s + 1))), t))
                }
                Some(Found::Local(s, t)) => Ok((TE::Local(s), t)),
                Some(Found::Frame(_, t)) => err(e.pos, self.agg_msg(&t, hint)),
                Some(Found::Sym(sym)) => match sym {
                    Sym::Const(i) => match self.const_val(i)? {
                        CVal::Typed(t, v) => Ok((TE::Const(v), t)),
                        CVal::Pair(t, a, b) => Ok((TE::Pair(Box::new(cell_te(a)), Box::new(TE::Const(b))), t)),
                        CVal::Rom(t, _) => err(e.pos, self.agg_msg(&t, hint)),
                        CVal::Untyped(_) => unreachable!(),
                    },
                    Sym::Global(_) if self.const_ctx => err(e.pos, format!("'{n}' is not a constant")),
                    Sym::Global(i) => match &self.globals[i].ty {
                        None => err(e.pos, format!("the type of '{n}' is not known here; give it a type")),
                        Some(t) if t.is_aggregate() => err(e.pos, self.agg_msg(t, hint)),
                        Some(t @ Ty::Slice(..)) => {
                            let GLoc::Cell(c) = self.globals[i].loc else { unreachable!() };
                            Ok((TE::Pair(Box::new(TE::GCell(c)), Box::new(TE::GCell(c + 1))), t.clone()))
                        }
                        Some(t) => Ok((TE::Global(i), t.clone())),
                    },
                    Sym::Struct(_) | Sym::Enum(_) => err(e.pos, format!("'{n}' is a type, not a value")),
                    Sym::Func(i) => {
                        // 関数の値（関数番号の定数。DESIGN.md §4.7）
                        self.func_sig(i)?;
                        self.not_task(i, e.pos)?;
                        self.note_use(i);
                        let f = &self.funcs[i];
                        let t = Ty::Fn(f.params.clone(), f.ret.clone().map(Box::new));
                        Ok((TE::Const(self.fidx(i) as u32), t))
                    }
                    Sym::Extern(_) => {
                        err(e.pos, format!("native function '{n}' cannot be used as a value (call it with ())"))
                    }
                },
            },
            ExprKind::Unary(o, x) => {
                let pos = e.pos;
                match o {
                    UnOp::Neg => {
                        let (t, ty) = self.check(x, hint)?;
                        if !(ty.is_int() || ty == Ty::F32) {
                            return err(pos, format!("operator '-' cannot be applied to type {}", self.tn(&ty)));
                        }
                        Ok(match t {
                            TE::Const(v) if ty == Ty::F32 => (TE::Const((-f32::from_bits(v)).to_bits()), ty),
                            TE::Const(v) => (TE::Const(normalize(&ty, 0u32.wrapping_sub(v))), ty),
                            t => (TE::Neg(Box::new(t), ty.clone()), ty),
                        })
                    }
                    UnOp::Not => {
                        let (t, ty) = self.check(x, Some(&Ty::Bool))?;
                        if ty != Ty::Bool {
                            return err(pos, format!("operator '!' needs a bool, found {}", self.tn(&ty)));
                        }
                        Ok(match t {
                            TE::Const(v) => (TE::Const(v ^ 1), ty),
                            t => (TE::Not(Box::new(t)), ty),
                        })
                    }
                    UnOp::BitNot => {
                        let (t, ty) = self.check(x, hint)?;
                        if !ty.is_int() {
                            return err(pos, format!("operator '~' needs an integer, found {}", self.tn(&ty)));
                        }
                        Ok(match t {
                            TE::Const(v) => (TE::Const(normalize(&ty, !v)), ty),
                            t => (TE::BitNot(Box::new(t), ty.clone()), ty),
                        })
                    }
                }
            }
            ExprKind::Binary(o, a, b) => {
                let o = *o;
                if o.is_logic() {
                    let ra = self.check(a, Some(&Ty::Bool))?;
                    let rb = self.check(b, Some(&Ty::Bool))?;
                    for (r, x) in [(&ra, a), (&rb, b)] {
                        if r.1 != Ty::Bool {
                            return err(x.pos, format!("operands of '{}' must be bool, found {}", o.text(), self.tn(&r.1)));
                        }
                    }
                    let and = o == BinOp::AndAnd;
                    return Ok((
                        match (ra.0, rb.0) {
                            (TE::Const(x), tb) if (x == 1) == and => tb, // true && b / false || b
                            (TE::Const(x), _) => TE::Const(x),          // false && b / true || b
                            (ta, tb) if and => TE::AndAnd(Box::new(ta), Box::new(tb)),
                            (ta, tb) => TE::OrOr(Box::new(ta), Box::new(tb)),
                        },
                        Ty::Bool,
                    ));
                }
                // 構造体どうしの比較は、決まった名前の関数 op_eq・op_lt に書き換える（DESIGN.md §10.13）
                if o.is_cmp() {
                    if let (Some(ra), Some(rb)) = (self.struct_operand(a)?, self.struct_operand(b)?) {
                        if ra.1 == rb.1 {
                            return self.struct_cmp(o, ra.0, rb.0, e.pos);
                        }
                    }
                }
                let oh = if o.is_cmp() { None } else { hint };
                let (ra, rb) = if self.is_untyped(a)? && !self.is_untyped(b)? {
                    let rb = self.check(b, oh)?;
                    let ra = self.check(a, Some(&rb.1))?;
                    (ra, rb)
                } else {
                    let ra = self.check(a, oh)?;
                    let rb = self.check(b, Some(&ra.1))?;
                    (ra, rb)
                };
                self.binary(o, e.pos, ra, rb)
            }
            ExprKind::Cast(x, t) => {
                let to = self.resolve_ty(t)?;
                if !to.is_scalar() || matches!(to, Ty::Fn(..)) {
                    return err(t.pos(), format!("cannot cast to type {}", self.tn(&to)));
                }
                if to.repr().is_int() && self.is_untyped(x)? {
                    let v = self.eval_untyped(x)?;
                    let (lo, hi) = to.repr().range();
                    if lo <= v && v <= hi {
                        return Ok((TE::Const(normalize(&to, v as u32)), to));
                    }
                }
                let (tx, from) = self.check(x, None)?;
                if from == to {
                    return Ok((tx, to));
                }
                if matches!(from, Ty::Fn(..)) {
                    return err(e.pos, format!("cannot cast {} to {}", self.tn(&from), self.tn(&to)));
                }
                // enum は整数とだけ相互に変換できる（中身の整数型どうしの変換になる）
                if matches!(from, Ty::Enum(..)) || matches!(to, Ty::Enum(..)) {
                    if !(from.repr().is_int() && to.repr().is_int())
                        || matches!((&from, &to), (Ty::Enum(..), Ty::Enum(..)))
                    {
                        return err(e.pos, format!("cannot cast {} to {}", self.tn(&from), self.tn(&to)));
                    }
                    let (fr, tr) = (from.repr().clone(), to.repr().clone());
                    return Ok(match tx {
                        TE::Const(v) => (TE::Const(fold_cast(&fr, &tr, v)), to),
                        _ if fr == tr => (tx, to),
                        tx => (TE::Cast(Box::new(tx), fr, tr), to),
                    });
                }
                if from == Ty::Bool || to == Ty::Bool || !from.is_scalar() {
                    let hint = if from == Ty::Bool || to == Ty::Bool { " (use a comparison to make a bool)" } else { "" };
                    return err(e.pos, format!("cannot cast {} to {}{hint}", self.tn(&from), self.tn(&to)));
                }
                Ok(match tx {
                    TE::Const(v) => (TE::Const(fold_cast(&from, &to, v)), to),
                    tx => (TE::Cast(Box::new(tx), from, to.clone()), to),
                })
            }
            ExprKind::Call(n, args) => {
                let (te, r) = self.call(n, args, e.pos, hint)?;
                match r {
                    Some(t) => Ok((te, t)),
                    None => err(e.pos, format!("function '{n}' does not return a value")),
                }
            }
            ExprKind::CallV(f, args) => {
                let (te, r) = self.call_value(f, args, e.pos)?;
                match r {
                    Some(t) => Ok((te, t)),
                    None => err(e.pos, "this function does not return a value"),
                }
            }
            ExprKind::ArrayLit(_) | ExprKind::ArrayRep(..) | ExprKind::StructLit(..) => err(
                e.pos,
                "an array or struct literal needs its type from context (a typed variable or constant, or an assignment)",
            ),
            ExprKind::Field(b, f) if self.enum_of(b).is_some() => {
                let i = self.enum_of(b).unwrap();
                self.enum_vals(i)?;
                self.note_variant(i, f, e.pos);
                match self.enums[i].vals.iter().find(|(n, _)| n == f) {
                    Some((_, v)) => Ok((TE::Const(*v), self.enum_ty(i))),
                    None => err(e.pos, format!("enum {} has no value '{f}'", self.tn(&self.enum_ty(i)))),
                }
            }
            ExprKind::Field(b, f) if f == "len" && self.slice_expr(b)?.is_some() => {
                let (te, _, _) = self.slice_expr(b)?.unwrap();
                Ok((slice_len(te), Ty::I32))
            }
            ExprKind::Range(x, a, b) => self.range(x, a.as_deref(), b.as_deref(), false, e.pos),
            ExprKind::Hidden(i) => Ok(self.hidden_vals[*i].clone()),
            ExprKind::Try(_) => err(e.pos, "'?' cannot be used here (it can be used in a statement of a function, but not in a constant, a global initializer, or the right side of && and ||)"),
            ExprKind::Index(b, i)
                if (self.templates.contains_key("op_index") || matches!(self.syms.get("op_index"), Some(Sym::Func(_))))
                    && matches!(self.infer_agg(b)?, Some(Ty::Struct(_))) =>
            {
                // 構造体の a[i] は op_index(&a, i)（読み取りだけ）
                let r = self.struct_operand(b)?.unwrap().0;
                let (te, t) = self.call("op_index", &[r, (**i).clone()], e.pos, hint)?;
                match t {
                    Some(t) => Ok((te, t)),
                    None => err(e.pos, "'op_index' must return a value"),
                }
            }
            ExprKind::Index(..) | ExprKind::Field(..) => {
                let (p, t) = self.place(e)?;
                if let Ty::Slice(..) = t {
                    // フィールド・要素のスライス（DESIGN.md §4.8）。ROM の表の決まった位置なら、中身をここで読む
                    if let Some(v) = self.rom_pair(&p) {
                        return Ok((v, t));
                    }
                    return Ok((TE::LoadPair(Box::new(p)), t));
                }
                if !t.is_scalar() && !matches!(t, Ty::Ref(..)) {
                    return err(e.pos, self.agg_msg(&t, hint));
                }
                Ok((TE::Load(Box::new(p), t.clone()), t))
            }
            ExprKind::Ref(x, m) => self.make_ref(x, *m, hint, e.pos),
            ExprKind::Deref(_) => err(
                e.pos,
                "'*' can only be used to copy a whole array or struct (`a = *r` or `*r = a`)",
            ),
        }
    }

    /// `&x`・`&mut x`（DESIGN.md §4.7）
    fn make_ref(&mut self, x: &Expr, m: bool, hint: Option<&Ty>, pos: Pos) -> Res<(TE, Ty)> {
        {
            let mut k = x;
            while let ExprKind::Paren(y) = &k.kind {
                k = y;
            }
            if let ExprKind::Range(rx, a, b) = &k.kind {
                // &x[a..b]・&mut x[a..b]（DESIGN.md §4.8）
                return self.range(rx, a.as_deref(), b.as_deref(), m, pos);
            }
        }
        if self.const_ctx {
            return err(pos, "references are not allowed in constant expressions");
        }
        if is_lit(x) {
            // 型は文脈から：&T なら T、&[T] ならリテラルの要素数の [T; N]
            let t = match hint {
                Some(Ty::Ref(t, _)) => (**t).clone(),
                Some(Ty::Slice(el, _)) => {
                    let mut k = x;
                    while let ExprKind::Paren(y) = &k.kind {
                        k = y;
                    }
                    let n = match &k.kind {
                        ExprKind::ArrayLit(es) => es.len() as u32,
                        ExprKind::ArrayRep(_, n) => {
                            let v = self.const_int(n)?;
                            if !(1..=0x7FFF_FFFF).contains(&v) {
                                return err(n.pos, "array length out of range");
                            }
                            v as u32
                        }
                        _ => return err(x.pos, format!("expected an array literal for {}", self.tn(hint.unwrap()))),
                    };
                    Ty::Arr(el.clone(), n)
                }
                _ => {
                    return err(
                        pos,
                        "a reference to a literal needs its type from context (a typed variable, a parameter or an assignment)",
                    )
                }
            };
            let mut ents = Vec::new();
            self.lit_flat(x, &t, 0, &mut ents)?;
            // 要素がすべて定数なら ROM（読み出し専用）。定数でない要素を含むものと &mut は、フレーム領域の
            // 名前のない場所に置く（ローカル由来。DESIGN.md §4.9）
            if !m {
                if let Some(bytes) = self.lit_bytes(&ents, &t) {
                    let off = self.rom_table(&bytes, x.pos)?;
                    return Ok((cell_te(0x8000_0000 | off), Ty::Ref(Box::new(t), false)));
                }
            }
            let size = self.size_of(&t);
            let off = self.frame_alloc(size, x.pos)?;
            let init = self.fx.as_ref().unwrap().loops.is_empty();
            return Ok((TE::FrameLit(off, ents, init), Ty::Ref(Box::new(t), m)));
        }
        let (p, t) = match self.place(x) {
            Ok(r) => r,
            Err(e) => {
                // スカラーの変数などは、型を添えて断る
                if let Ok((_, t)) = self.check(x, None) {
                    return err(pos, format!("a reference can only point to an array or struct, not {}", self.tn(&t)));
                }
                return Err(e);
            }
        };
        if !t.is_aggregate() {
            return err(pos, format!("a reference can only point to an array or struct, not {}", self.tn(&t)));
        }
        if m && p.ro {
            return err(pos, format!("cannot make a '&mut' reference: {}", Self::ro_what(&p)));
        }
        let te = match (&p.base, p.steps.is_empty()) {
            (Base::Dyn(b), true) => (**b).clone(),
            _ => TE::Addr(Box::new(p)),
        };
        Ok((te, Ty::Ref(Box::new(t), m)))
    }

    fn ro_what(p: &Place) -> &'static str {
        match p.base {
            Base::Static(_) | Base::Frame(_) => "the data is a constant in ROM",
            Base::Dyn(_) => "the data is behind a '&' reference (read-only)",
        }
    }

    fn ro_msg(p: &Place) -> String {
        match p.base {
            Base::Static(_) | Base::Frame(_) => "cannot assign to a constant table (it is in ROM)".into(),
            Base::Dyn(_) => "cannot assign through a '&' reference (it is read-only; use '&mut')".into(),
        }
    }

    /// 式がスライスの変数なら (ref, 要素数, 要素の型, &mut か)。式は評価しない
    fn slice_of(&mut self, e: &Expr) -> Res<Option<(TE, TE, Ty, bool)>> {
        match &e.kind {
            ExprKind::Paren(x) => self.slice_of(x),
            ExprKind::Ident(n) => Ok(match self.lookup_at(n, e.pos) {
                Some(Found::Local(s, Ty::Slice(el, m))) => Some((TE::Local(s), TE::Local(s + 1), *el, m)),
                Some(Found::Sym(Sym::Global(i))) if !self.const_ctx => {
                    match (&self.globals[i].ty, &self.globals[i].loc) {
                        (Some(Ty::Slice(el, m)), GLoc::Cell(c)) => {
                            Some((TE::GCell(*c), TE::GCell(*c + 1), (**el).clone(), *m))
                        }
                        _ => None,
                    }
                }
                _ => None,
            }),
            _ => Ok(None),
        }
    }

    /// 式がスライスの値（変数・フィールド・要素・呼び出し・範囲・文字列リテラル・const）なら
    /// (2 セルの値, 要素の型, &mut か)。配列・構造体の位置などなら None
    fn slice_expr(&mut self, e: &Expr) -> Res<Option<(TE, Ty, bool)>> {
        Ok(match &e.kind {
            ExprKind::Paren(x) => return self.slice_expr(x),
            ExprKind::Ident(n) => {
                if let Some((r, l, el, m)) = self.slice_of(e)? {
                    return Ok(Some((TE::Pair(Box::new(r), Box::new(l)), el, m)));
                }
                match self.lookup_at(n, e.pos) {
                    Some(Found::Sym(Sym::Const(i))) => match self.const_val(i)? {
                        CVal::Pair(Ty::Slice(el, m), a, b) => {
                            Some((TE::Pair(Box::new(cell_te(a)), Box::new(TE::Const(b))), *el, m))
                        }
                        _ => None,
                    },
                    _ => None,
                }
            }
            ExprKind::Str(_) | ExprKind::Range(..) | ExprKind::Call(..) | ExprKind::CallV(..) => {
                let (te, t) = self.check(e, None)?;
                match t {
                    Ty::Slice(el, m) => Some((te, *el, m)),
                    _ => None,
                }
            }
            ExprKind::Field(b, _) if self.enum_of(b).is_some() => None,
            ExprKind::Index(..) | ExprKind::Field(..) | ExprKind::Deref(_) => match self.place(e) {
                Ok((p, Ty::Slice(el, m))) => match self.rom_pair(&p) {
                    Some(v) => Some((v, *el, m)),
                    None => Some((TE::LoadPair(Box::new(p)), *el, m)),
                },
                _ => None,
            },
            _ => None,
        })
    }

    /// 範囲 x[a..b]（DESIGN.md §4.8）。m は &mut x[a..b]
    fn range(&mut self, x: &Expr, a: Option<&Expr>, b: Option<&Expr>, m: bool, pos: Pos) -> Res<(TE, Ty)> {
        // 元：スライスの値か、配列の位置（グローバル・ROM の表・&[T; N] の先）
        let (base, el, writable, stat) = match self.slice_expr(x)? {
            Some((te, el, sm)) => {
                let stat = match &te {
                    TE::Pair(r, _) => const_cell(r).map(|v| (v, false)),
                    _ => None,
                };
                (te, el, sm, stat)
            }
            None => {
                let (p, t) = match self.place(x) {
                    Ok(r) => r,
                    Err(e) => {
                        // スカラーの値などは、型を添えて断る
                        if let Ok((_, t)) = self.check(x, None) {
                            return err(x.pos, format!("cannot take a range of a value of type {}", self.tn(&t)));
                        }
                        return Err(e);
                    }
                };
                let Ty::Arr(el, n) = t else {
                    return err(x.pos, format!("cannot take a range of a value of type {}", self.tn(&t)));
                };
                let stat = match p.base {
                    Base::Static(b) | Base::Frame(b) if p.steps.iter().all(|s| matches!(s, Step::Off(_))) => Some((
                        p.steps.iter().fold(b, |a, s| if let Step::Off(o) = s { a + o } else { a }),
                        matches!(p.base, Base::Frame(_)),
                    )),
                    _ => None,
                };
                let ro = p.ro;
                let r = match (&p.base, p.steps.is_empty()) {
                    (Base::Dyn(b), true) => (**b).clone(),
                    _ => TE::Addr(Box::new(p)),
                };
                (TE::Pair(Box::new(r), Box::new(TE::Const(n))), *el, !ro, stat)
            }
        };
        if m && !writable {
            return err(pos, "cannot make a '&mut' range: the data is read-only (a constant in ROM, or behind '&')");
        }
        let bound = |this: &mut Self, e: Option<&Expr>| -> Res<Option<TE>> {
            let Some(e) = e else { return Ok(None) };
            let (te, t) = this.check(e, Some(&Ty::I32))?;
            if t != Ty::I32 {
                return err(e.pos, format!("range bounds must be i32, found {}", this.tn(&t)));
            }
            if let TE::Const(v) = te {
                if (v as i32) < 0 {
                    return err(e.pos, format!("range bound {} is negative", v as i32));
                }
            }
            Ok(Some(te))
        };
        let ta = bound(self, a)?;
        let tb = bound(self, b)?;
        let n = match &base {
            TE::Pair(_, n) => match **n {
                TE::Const(c) => Some(c),
                _ => None,
            },
            _ => None,
        };
        let ca = match &ta {
            None => Some(0),
            Some(TE::Const(v)) => Some(*v),
            _ => None,
        };
        let cb = match &tb {
            None => n,
            Some(TE::Const(v)) => Some(*v),
            _ => None,
        };
        if let (Some(a), Some(b)) = (ca, cb) {
            if a > b {
                return err(pos, format!("range start {a} is greater than its end {b}"));
            }
        }
        if let (Some(b), Some(n)) = (cb, n) {
            if b > n {
                return err(pos, format!("range end {b} is out of bounds for length {n}"));
            }
        }
        let size = self.size_of(&el);
        let t = Ty::Slice(Box::new(el), m);
        // 元の番地・長さ・a・b がすべて決まっていれば、ここで計算する
        if let (Some((st, frame)), Some(a), Some(b)) = (stat, ca, cb) {
            let addr = st + a * size;
            let r = if frame {
                TE::Addr(Box::new(Place::frame(addr)))
            } else if addr & 0x8000_0000 != 0 {
                cell_te(addr)
            } else {
                TE::Addr(Box::new(Place::stat(addr)))
            };
            return Ok((TE::Pair(Box::new(r), Box::new(TE::Const(b - a))), t));
        }
        Ok((TE::Range(Box::new(base), ta.map(Box::new), tb.map(Box::new), size), t))
    }

    /// 位置が ROM の表の決まった場所なら、そこにあるスライス（ref と要素数）
    fn rom_pair(&self, p: &Place) -> Option<TE> {
        let Base::Static(b) = p.base else { return None };
        let mut addr = b;
        for st in &p.steps {
            let Step::Off(o) = st else { return None };
            addr += o;
        }
        if addr & 0x8000_0000 == 0 {
            return None;
        }
        let o = (addr & 0x7FFF_FFFF) as usize;
        let rd = |k: usize| self.rom.get(k..k + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
        Some(TE::Pair(Box::new(cell_te(rd(o)?)), Box::new(TE::Const(rd(o + 4)?))))
    }

    /// 参照の値の式なら、その先の位置
    fn ref_place(&mut self, e: &Expr) -> Res<Option<(Place, Ty)>> {
        match &e.kind {
            ExprKind::Paren(x) => self.ref_place(x),
            ExprKind::Ident(n) => Ok(match self.lookup_at(n, e.pos) {
                Some(Found::Local(s, Ty::Ref(t, m))) => Some((Place::dyn_(TE::Local(s), !m), *t)),
                Some(Found::Sym(Sym::Global(i))) if !self.const_ctx => match self.globals[i].ty.clone() {
                    Some(Ty::Ref(t, m)) => Some((Place::dyn_(TE::Global(i), !m), *t)),
                    _ => None,
                },
                _ => None,
            }),
            ExprKind::Call(..) | ExprKind::CallV(..) => {
                let (te, t) = self.check(e, None)?;
                match t {
                    Ty::Ref(t, m) => Ok(Some((Place::dyn_(te, !m), *t))),
                    Ty::Slice(..) => Ok(None),
                    t => err(e.pos, format!("expected an array or struct, found {}", self.tn(&t))),
                }
            }
            _ => Ok(None),
        }
    }

    /// 構造体の値の式（場所）なら、それへの参照を作る式と、構造体の型
    fn struct_operand(&mut self, e: &Expr) -> Res<Option<(Expr, Ty)>> {
        if let Some(t @ Ty::Struct(_)) = self.infer_agg(e)? {
            return Ok(Some((Expr { kind: ExprKind::Ref(Box::new(e.clone()), false), pos: e.pos }, t)));
        }
        Ok(None)
    }

    /// 構造体どうしの比較：op_eq(a, b)・op_lt(a, b)（引数は参照）。`!=` `<=` `>=` は op_eq・op_lt の否定で作る
    fn struct_cmp(&mut self, o: BinOp, a: Expr, b: Expr, pos: Pos) -> Res<(TE, Ty)> {
        let (f, args, neg) = match o {
            BinOp::Eq => ("op_eq", [a, b], false),
            BinOp::Ne => ("op_eq", [a, b], true),
            BinOp::Lt => ("op_lt", [a, b], false),
            BinOp::Gt => ("op_lt", [b, a], false),
            BinOp::Le => ("op_lt", [b, a], true),
            BinOp::Ge => ("op_lt", [a, b], true),
            _ => unreachable!(),
        };
        if !self.templates.contains_key(f) && !matches!(self.syms.get(f), Some(Sym::Func(_))) {
            return err(pos, format!("'{}' on a struct needs a function '{f}(a: &S, b: &S) -> bool'", o.text()));
        }
        let (te, t) = self.call(f, &args, pos, None)?;
        if t != Some(Ty::Bool) {
            return err(pos, format!("'{f}' must return bool"));
        }
        Ok((if neg { TE::Not(Box::new(te)) } else { te }, Ty::Bool))
    }

    /// `E.V` の E が enum の名前なら、その番号
    fn enum_of(&self, b: &Expr) -> Option<usize> {
        match &b.kind {
            ExprKind::Ident(n) => match self.lookup_at(n, b.pos) {
                Some(Found::Sym(Sym::Enum(i))) => Some(i),
                _ => None,
            },
            _ => None,
        }
    }

    /// 値の位置に集約型を書いたときのエラー（参照が要る文脈なら & を勧める）
    fn agg_msg(&self, t: &Ty, hint: Option<&Ty>) -> String {
        match hint {
            Some(w @ (Ty::Ref(..) | Ty::Slice(..))) => {
                format!("mismatched types: expected {}, found {} (make a reference with '&')", self.tn(w), self.tn(t))
            }
            _ => self.agg_value_msg(t),
        }
    }

    fn agg_value_msg(&self, t: &Ty) -> String {
        format!("a value of type {} cannot be used here (use its elements or fields)", self.tn(t))
    }

    fn binary(&mut self, o: BinOp, pos: Pos, (ta, tya): (TE, Ty), (tb, tyb): (TE, Ty)) -> Res<(TE, Ty)> {
        if matches!(o, BinOp::Eq | BinOp::Ne) && tya.is_bytes() && tyb.is_bytes() {
            // str どうし（&mut [u8] を含む）：隠れた関数 __str_eq で比べる（DESIGN.md §4.8）
            self.note_use(self.funcs.len());
            return Ok((TE::StrEq(Box::new(ta), Box::new(tb), o == BinOp::Ne), Ty::Bool));
        }
        if tya != tyb {
            return err(pos, format!("mismatched types in '{}': {} and {}", o.text(), self.tn(&tya), self.tn(&tyb)));
        }
        let ok = match o {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                tya.is_int() || tya == Ty::F32
            }
            BinOp::Rem | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Shr => tya.is_int(),
            BinOp::Eq | BinOp::Ne => tya.is_scalar(),
            BinOp::AndAnd | BinOp::OrOr => unreachable!(),
        };
        if !ok {
            return err(pos, format!("operator '{}' cannot be applied to type {}", o.text(), self.tn(&tya)));
        }
        let rt = if o.is_cmp() { Ty::Bool } else { tya.clone() };
        if let (TE::Const(a), TE::Const(b)) = (&ta, &tb) {
            let v = fold_bin(o, &tya, *a, *b).map_err(|m| Diag::new(pos, m))?;
            return Ok((TE::Const(v), rt));
        }
        Ok((TE::Bin(o, Box::new(ta), Box::new(tb), tya), rt))
    }

    fn call(&mut self, n: &str, args: &[Expr], pos: Pos, hint: Option<&Ty>) -> Res<(TE, Option<Ty>)> {
        if BUILTINS.contains(&n) || n.starts_with('$') {
            return self.builtin(n, args, pos, hint);
        }
        if self.const_ctx {
            return err(pos, "function calls are not allowed in constant expressions");
        }
        if let Some(&di) = self.templates.get(n) {
            return self.call_generic(di, n, args, pos, hint);
        }
        let (params, ret, target) = match self.lookup_at(n, pos) {
            Some(Found::Local(_, Ty::Fn(..))) => {
                return self.call_value(&Expr { kind: ExprKind::Ident(n.to_string()), pos }, args, pos);
            }
            Some(Found::Sym(Sym::Global(i))) if matches!(self.globals[i].ty, Some(Ty::Fn(..))) => {
                return self.call_value(&Expr { kind: ExprKind::Ident(n.to_string()), pos }, args, pos);
            }
            Some(Found::Sym(Sym::Const(i))) if matches!(self.const_val(i)?, CVal::Typed(Ty::Fn(..), _)) => {
                return self.call_value(&Expr { kind: ExprKind::Ident(n.to_string()), pos }, args, pos);
            }
            Some(Found::Sym(Sym::Func(i))) => {
                self.func_sig(i)?;
                self.not_task(i, pos)?;
                (self.funcs[i].params.clone(), self.funcs[i].ret.clone(), Ok(i))
            }
            Some(Found::Sym(Sym::Extern(i))) => (self.externs[i].params.clone(), self.externs[i].ret.clone(), Err(i)),
            None => return err(pos, format!("unknown function '{n}'{}", self.suggest(n))),
            Some(_) => return err(pos, format!("'{n}' is not a function")),
        };
        if args.len() != params.len() {
            return err(
                pos,
                format!("function '{n}' takes {} argument(s) but {} were given", params.len(), args.len()),
            );
        }
        let mut tes = Vec::new();
        for (a, p) in args.iter().zip(&params) {
            let (te, t) = self.check(a, Some(p))?;
            tes.push(self.conv(p, te, &t, a.pos)?);
        }
        Ok(match target {
            Ok(i) => {
                self.note_use(i);
                (TE::Call(self.fidx(i), tes), ret)
            }
            Err(i) => {
                let id = self.native_id(i, pos)?;
                (TE::CallN(id, tes, ret.clone()), ret)
            }
        })
    }

    /// 関数の値の呼び出し（引数を積んでから関数の値を積み、CALLI。DESIGN.md §4.7）
    fn call_value(&mut self, f: &Expr, args: &[Expr], pos: Pos) -> Res<(TE, Option<Ty>)> {
        if self.const_ctx {
            return err(pos, "function calls are not allowed in constant expressions");
        }
        let (tf, t) = self.check(f, None)?;
        let Ty::Fn(params, ret) = t else {
            return match &f.kind {
                ExprKind::Ident(n) => err(pos, format!("'{n}' is not a function")),
                _ => err(pos, format!("only a function or a function value can be called, found {}", self.tn(&t))),
            };
        };
        if args.len() != params.len() {
            return err(pos, format!("this function takes {} argument(s) but {} were given", params.len(), args.len()));
        }
        let mut tes = Vec::new();
        for (a, p) in args.iter().zip(&params) {
            let (te, t) = self.check(a, Some(p))?;
            tes.push(self.conv(p, te, &t, a.pos)?);
        }
        let n = params.iter().map(Ty::cells).sum::<u32>() as u8;
        let ret = ret.map(|r| *r);
        Ok((TE::CallI(Box::new(tf), tes, n, ret.as_ref().map_or(0, Ty::cells) as u8), ret))
    }

    /// 同じ型になる 2 つの式を検査する（型の付いていない定数は相手の型にする）
    fn check_pair(&mut self, a: &Expr, b: &Expr, hint: Option<&Ty>) -> Res<((TE, Ty), (TE, Ty))> {
        if self.is_untyped(a)? && !self.is_untyped(b)? {
            let rb = self.check(b, hint)?;
            let ra = self.check(a, Some(&rb.1))?;
            Ok((ra, rb))
        } else {
            let ra = self.check(a, hint)?;
            let rb = self.check(b, Some(&ra.1))?;
            Ok((ra, rb))
        }
    }

    /// 組み込みの関数（DESIGN.md §4.7）
    fn builtin(&mut self, n: &str, args: &[Expr], pos: Pos, hint: Option<&Ty>) -> Res<(TE, Option<Ty>)> {
        if n == "print" || n == "println" {
            return self.print(n == "println", args, pos);
        }
        if n == "format" {
            return self.format(args, pos);
        }
        let want = match n {
            "min" | "max" | "unwrap_or" | "err_or" => 2,
            _ => 1,
        };
        if args.len() != want {
            return err(pos, format!("'{n}' takes {want} argument(s) but {} were given", args.len()));
        }
        if self.const_ctx && matches!(n, "assert" | "trap") {
            return err(pos, format!("'{n}' is not allowed in constant expressions"));
        }
        match n {
            "min" | "max" => {
                let ((ta, t), (tb, tb_ty)) = self.check_pair(&args[0], &args[1], hint)?;
                if t != tb_ty {
                    return err(pos, format!("mismatched types in '{n}': {} and {}", self.tn(&t), self.tn(&tb_ty)));
                }
                if !(t.is_int() || t == Ty::F32) {
                    return err(pos, format!("'{n}' needs integers or f32, found {}", self.tn(&t)));
                }
                let is_max = n == "max";
                if let (TE::Const(a), TE::Const(b)) = (&ta, &tb) {
                    let take_b = if t == Ty::F32 {
                        let (x, y) = (f32::from_bits(*a), f32::from_bits(*b));
                        x.is_nan() || if is_max { y > x } else { y < x }
                    } else {
                        fold_bin(if is_max { BinOp::Lt } else { BinOp::Gt }, &t, *a, *b) == Ok(1)
                    };
                    return Ok((TE::Const(if take_b { *b } else { *a }), Some(t)));
                }
                Ok((TE::MinMax(is_max, Box::new(ta), Box::new(tb), t.clone()), Some(t)))
            }
            "abs" => {
                let (ta, t) = self.check(&args[0], hint)?;
                if !(t.is_signed() || t == Ty::F32) {
                    return err(pos, format!("'abs' needs a signed integer or f32, found {}", self.tn(&t)));
                }
                if let TE::Const(v) = ta {
                    let r = if t == Ty::F32 {
                        v & 0x7FFF_FFFF
                    } else if (v as i32) < 0 {
                        normalize(&t, 0u32.wrapping_sub(v))
                    } else {
                        v
                    };
                    return Ok((TE::Const(r), Some(t)));
                }
                Ok((TE::Abs(Box::new(ta), t.clone()), Some(t)))
            }
            "Ok" | "Err" => {
                let Some(h @ Ty::Result(t, e)) = hint else {
                    return err(pos, format!("'{n}' needs the Result type from its context (a return value, an argument, or a variable with a type)"));
                };
                let want = if n == "Ok" { t } else { e };
                let (te, ty) = self.check(&args[0], Some(want))?;
                let te = self.conv(want, te, &ty, args[0].pos)?;
                let tag = (n == "Err") as u32;
                Ok((TE::Pair(Box::new(TE::Const(tag)), Box::new(te)), Some(h.clone())))
            }
            // match r { Ok(v) => ... Err(e) => ... } の変数の値（パーサーが書き直したものだけ）
            "$ok_val" | "$err_val" => {
                let (te, ty) = self.check(&args[0], None)?;
                let Ty::Result(t, e) = &ty else {
                    return err(pos, format!("match with Ok(..) and Err(..) needs a Result, found {}", self.tn(&ty)));
                };
                let vt = if n == "$ok_val" { t } else { e };
                Ok((slice_len(te), Some((**vt).clone())))
            }
            "is_ok" | "is_err" => {
                let (te, ty) = self.check(&args[0], None)?;
                if !matches!(ty, Ty::Result(..)) {
                    return err(args[0].pos, format!("'{n}' needs a Result, found {}", self.tn(&ty)));
                }
                Ok((TE::ResTag(Box::new(te), n == "is_ok"), Some(Ty::Bool)))
            }
            "unwrap_or" | "err_or" => {
                let (te, ty) = self.check(&args[0], None)?;
                let Ty::Result(t, e) = &ty else {
                    return err(args[0].pos, format!("'{n}' needs a Result, found {}", self.tn(&ty)));
                };
                let (want, tag) = if n == "unwrap_or" { (&**t, 0) } else { (&**e, 1) };
                let (d, dt) = self.check(&args[1], Some(want))?;
                let d = self.conv(want, d, &dt, args[1].pos)?;
                Ok((TE::ResOr(Box::new(te), Box::new(d), tag), Some(want.clone())))
            }
            "f32_bits" | "f32_from_bits" => {
                // f32 のビット列の読み替え（DESIGN.md §4.7）：セルはそのままで型だけを変える（命令は出さない）
                let (from, to) = if n == "f32_bits" { (Ty::F32, Ty::U32) } else { (Ty::U32, Ty::F32) };
                let (te, t) = self.check(&args[0], Some(&from))?;
                if t != from {
                    return err(args[0].pos, format!("'{n}' needs {}, found {}", self.tn(&from), self.tn(&t)));
                }
                Ok((te, Some(to)))
            }
            "assert" => {
                let c = self.cond(&args[0])?;
                Ok((TE::Assert(Box::new(c)), None))
            }
            _ => {
                let (te, t) = self.check(&args[0], Some(&Ty::I32))?;
                let TE::Const(c) = te else {
                    return err(args[0].pos, "trap code must be a constant");
                };
                if !t.is_int() {
                    return err(args[0].pos, format!("trap code must be an integer, found {}", self.tn(&t)));
                }
                let v = cell_value(&t, c);
                if !(0..=255).contains(&v) {
                    return err(args[0].pos, format!("trap code must be 0..255, found {v}"));
                }
                Ok((TE::Trap(v as u8), None))
            }
        }
    }

    /// print・println（DESIGN.md §4.8・§4.10）：値ごとに write_str・write_i32・write_u32・write_f32（書式があれば
    /// pps_write_*）を呼ぶ並び。隣り合う文字列の定数（定数の整数・bool と、println の改行を含む）は 1 つにまとめる
    fn print(&mut self, ln: bool, args: &[Expr], pos: Pos) -> Res<(TE, Option<Ty>)> {
        if self.const_ctx {
            return err(
                pos,
                format!("'{}' is not allowed in constant expressions", if ln { "println" } else { "print" }),
            );
        }
        if !ln && args.is_empty() {
            return err(pos, "'print' takes at least 1 argument (use 'println()' for an empty line)");
        }
        let mut items = self.fmt_items(args)?;
        if ln {
            items.push(PrintItem::Lit(b"\n".to_vec()));
        }
        let mut items = merge_lits(items);
        if let Some(l) = self.print_lead.take() {
            if let Some(PrintItem::Lit(s)) = items.first_mut() {
                if s.starts_with(&l) {
                    s.drain(..l.len());
                    if s.is_empty() {
                        items.remove(0);
                    }
                }
            }
        }
        if let (Some(PrintItem::Lit(s)), Some(_)) = (items.last_mut(), &self.print_tail) {
            s.extend(self.print_tail.take().unwrap());
        }
        let mut seq = Vec::new();
        for it in items {
            let call = match it {
                PrintItem::Lit(s) => {
                    let v = self.str_lit(&s, pos)?;
                    self.std_call("write_str", vec![v], pos)?
                }
                PrintItem::Str(v, 0, p) => self.std_call("write_str", vec![v], p)?,
                PrintItem::Str(v, spec, p) => self.std_call("pps_write_str", vec![v, TE::Const(spec)], p)?,
                PrintItem::Int(v, signed, 0, p) => {
                    self.std_call(if signed { "write_i32" } else { "write_u32" }, vec![v], p)?
                }
                PrintItem::Int(v, signed, spec, p) => {
                    self.std_call(if signed { "pps_write_i32" } else { "pps_write_u32" }, vec![v, TE::Const(spec)], p)?
                }
                PrintItem::F32(v, None, p) => self.std_call("write_f32", vec![v], p)?,
                PrintItem::F32(v, Some(spec), p) => self.std_call("pps_write_f32", vec![v, TE::Const(spec)], p)?,
            };
            seq.push(call);
        }
        Ok((TE::Seq(seq), None))
    }

    /// format(buf, ...)（DESIGN.md §4.10）：値ごとに fmt_str・fmt_i32・fmt_u32・pps_fmt_f32・fmt_f32 を呼んで位置を進め、
    /// 書いた部分 buf[0..位置] を返す。入りきらない分は捨てる
    fn format(&mut self, args: &[Expr], pos: Pos) -> Res<(TE, Option<Ty>)> {
        if self.const_ctx {
            return err(pos, "'format' is not allowed in constant expressions");
        }
        let Some(first) = args.first() else {
            return err(pos, "'format' needs a buffer of type &mut [u8] as its first argument");
        };
        let want = Ty::Slice(Box::new(Ty::U8), true);
        let (tb, t) = self.check(first, Some(&want))?;
        let buf = match t {
            Ty::Slice(ref e, true) | Ty::Ref(ref e, true)
                if matches!(**e, Ty::U8) || matches!(**e, Ty::Arr(ref x, _) if **x == Ty::U8) =>
            {
                self.conv(&want, tb, &t, first.pos)?
            }
            _ => {
                return err(
                    first.pos,
                    format!("the first argument of 'format' must be a buffer of type &mut [u8], found {}", self.tn(&t)),
                )
            }
        };
        let items = self.fmt_items(&args[1..])?;
        let mut calls = Vec::new();
        let head = || vec![TE::FmtBuf, TE::FmtPos];
        for it in merge_lits(items) {
            let call = match it {
                PrintItem::Lit(s) => {
                    let v = self.str_lit(&s, pos)?;
                    let mut a = head();
                    a.extend([v, TE::Const(0)]);
                    self.std_call("fmt_str", a, pos)?
                }
                PrintItem::Str(v, spec, p) => {
                    let mut a = head();
                    a.extend([v, TE::Const(spec)]);
                    self.std_call("fmt_str", a, p)?
                }
                PrintItem::Int(v, signed, spec, p) => {
                    let mut a = head();
                    a.extend([v, TE::Const(spec)]);
                    self.std_call(if signed { "fmt_i32" } else { "fmt_u32" }, a, p)?
                }
                PrintItem::F32(v, None, p) => {
                    let mut a = head();
                    a.push(v);
                    self.std_call("fmt_f32", a, p)?
                }
                PrintItem::F32(v, Some(spec), p) => {
                    let mut a = head();
                    a.extend([v, TE::Const(spec)]);
                    self.std_call("pps_fmt_f32", a, p)?
                }
            };
            calls.push(call);
        }
        Ok((TE::Format(Box::new(buf), calls), Some(Ty::Slice(Box::new(Ty::U8), false))))
    }

    /// print・format の引数を部分に分ける（f"..." は中身に展開する）
    fn fmt_items(&mut self, args: &[Expr]) -> Res<Vec<PrintItem>> {
        let mut items = Vec::new();
        for a in args {
            match &a.kind {
                ExprKind::FStr(parts) => {
                    for part in parts {
                        match part {
                            FPartE::Lit(s) => items.push(PrintItem::Lit(s.clone())),
                            FPartE::Expr(e, spec) => self.print_value(e, spec.as_ref(), &mut items)?,
                        }
                    }
                }
                _ => self.print_value(a, None, &mut items)?,
            }
        }
        Ok(items)
    }

    /// print・format の値 1 つ。書式（DESIGN.md §4.10）は型に合うかを調べ、定数ならここで文字列にする
    fn print_value(&mut self, e: &Expr, spec: Option<&FmtSpec>, items: &mut Vec<PrintItem>) -> Res<()> {
        let sp = spec.copied().unwrap_or(FmtSpec { radix: 10, ..FmtSpec::default() });
        let enc = |s: &FmtSpec| -> u32 {
            s.width as u32
                | (s.zero as u32) << 8
                | if s.radix == 10 { 0 } else { (s.radix as u32) << 16 }
                | (s.upper as u32) << 24
                | (s.prec.unwrap_or(0) as u32) << 28
        };
        let int_only = sp.zero || sp.radix != 10;
        let what = |t: &str| format!("format spec '{}' cannot be used with a value of type {t}", spec_text(&sp));
        if let ExprKind::Str(s) = &e.kind {
            if int_only || sp.prec.is_some() {
                return err(sp.pos, what("str"));
            }
            items.push(PrintItem::Lit(pad_left(s, sp.width, b' ')));
            return Ok(());
        }
        if self.is_untyped(e)? {
            if sp.prec.is_some() {
                return err(sp.pos, what("i32"));
            }
            // 型の付いていない整数の定数は i32 として書く（書式がなければそのまま 10 進）
            let v = self.eval_untyped(e)?;
            if spec.is_none() {
                items.push(PrintItem::Lit(v.to_string().into_bytes()));
            } else {
                let c = self.int_const(&Ty::I32, v, e.pos)?;
                // 16 進・2 進は u32 のビットとして書く（-1 は ffffffff）
                let s = if sp.radix == 10 {
                    fmt_int_const(c as i32 as i64, &Ty::I32, &sp)
                } else {
                    fmt_int_const(c as i64, &Ty::U32, &sp)
                };
                items.push(PrintItem::Lit(s));
            }
            return Ok(());
        }
        let (te, t) = self.check(e, None)?;
        let r = t.repr().clone();
        if matches!(t, Ty::Fn(..)) {
            return err(e.pos, format!("cannot print a value of type {}", self.tn(&t)));
        }
        let tn = self.tn(&t);
        if t.is_bytes() || r == Ty::Bool {
            if int_only || sp.prec.is_some() {
                return err(sp.pos, what(&tn));
            }
            let v = if r == Ty::Bool {
                match te {
                    TE::Const(v) => {
                        let s: &[u8] = if v != 0 { b"true" } else { b"false" };
                        items.push(PrintItem::Lit(pad_left(s, sp.width, b' ')));
                        return Ok(());
                    }
                    c => {
                        let (t, f) = (self.str_lit(b"true", e.pos)?, self.str_lit(b"false", e.pos)?);
                        TE::Select(Box::new(c), Box::new(t), Box::new(f))
                    }
                }
            } else {
                te
            };
            items.push(PrintItem::Str(v, enc(&sp), e.pos));
        } else if r.is_int() {
            if sp.prec.is_some() {
                return err(sp.pos, what(&tn));
            }
            // 符号付きの 16 進・2 進は同じ幅の符号なしとして書く（i8 の -1 は ff）
            let (te, r) = if r.is_signed() && sp.radix != 10 {
                let u = match r {
                    Ty::I8 => Ty::U8,
                    Ty::I16 => Ty::U16,
                    _ => Ty::U32,
                };
                match te {
                    TE::Const(v) => (TE::Const(normalize(&u, v)), u),
                    te => (TE::Cast(Box::new(te), r.clone(), u.clone()), u),
                }
            } else {
                (te, r)
            };
            match te {
                // 定数はここで文字列にする
                TE::Const(v) => items.push(PrintItem::Lit(fmt_int_const(cell_value(&r, v), &r, &sp))),
                te => items.push(PrintItem::Int(te, r.is_signed(), enc(&sp), e.pos)),
            }
        } else if r == Ty::F32 {
            if int_only {
                return err(sp.pos, what("f32"));
            }
            match sp.prec {
                None if sp.width > 0 => {
                    return err(sp.pos, "a width for f32 needs a precision (e.g. '{x:8.2}')");
                }
                None => items.push(PrintItem::F32(te, None, e.pos)),
                Some(_) => items.push(PrintItem::F32(te, Some(enc(&sp)), e.pos)),
            }
        } else {
            return err(e.pos, format!("cannot print a value of type {tn}"));
        }
        Ok(())
    }

    /// print・format が使う標準の関数（std/std.pico・std/std_f32.pico）を名前で探して呼ぶ。型は決まっている
    fn std_call(&mut self, name: &str, args: Vec<TE>, pos: Pos) -> Res<TE> {
        let s = || Ty::Slice(Box::new(Ty::U8), false);
        let b = || Ty::Slice(Box::new(Ty::U8), true);
        let (want, ret, decl, file): (Vec<Ty>, Option<Ty>, &str, &str) = match name {
            "write_str" => (vec![s()], None, "extern fn write_str(s: str)", "std/std.pico"),
            "write_i32" => (vec![Ty::I32], None, "fn write_i32(v: i32)", "std/std.pico"),
            "write_u32" => (vec![Ty::U32], None, "fn write_u32(v: u32)", "std/std.pico"),
            "write_f32" => (vec![Ty::F32], None, "extern fn write_f32(v: f32)", "std/std_f32.pico"),
            "pps_write_str" => (vec![s(), Ty::U32], None, "fn pps_write_str(s: str, spec: u32)", "std/std.pico"),
            "pps_write_i32" => (vec![Ty::I32, Ty::U32], None, "fn pps_write_i32(v: i32, spec: u32)", "std/std.pico"),
            "pps_write_u32" => (vec![Ty::U32, Ty::U32], None, "fn pps_write_u32(v: u32, spec: u32)", "std/std.pico"),
            "pps_write_f32" => {
                (vec![Ty::F32, Ty::U32], None, "fn pps_write_f32(v: f32, spec: u32)", "std/std_f32.pico")
            }
            "fmt_str" => (
                vec![b(), Ty::I32, s(), Ty::U32],
                Some(Ty::I32),
                "fn fmt_str(buf: &mut [u8], p: i32, s: str, spec: u32) -> i32",
                "std/std.pico",
            ),
            "fmt_i32" => (
                vec![b(), Ty::I32, Ty::I32, Ty::U32],
                Some(Ty::I32),
                "fn fmt_i32(buf: &mut [u8], p: i32, v: i32, spec: u32) -> i32",
                "std/std.pico",
            ),
            "fmt_u32" => (
                vec![b(), Ty::I32, Ty::U32, Ty::U32],
                Some(Ty::I32),
                "fn fmt_u32(buf: &mut [u8], p: i32, v: u32, spec: u32) -> i32",
                "std/std.pico",
            ),
            "pps_fmt_f32" => (
                vec![b(), Ty::I32, Ty::F32, Ty::U32],
                Some(Ty::I32),
                "fn pps_fmt_f32(buf: &mut [u8], p: i32, v: f32, spec: u32) -> i32",
                "std/std_f32.pico",
            ),
            _ => (
                vec![b(), Ty::I32, Ty::F32],
                Some(Ty::I32),
                "extern fn fmt_f32(buf: &mut [u8], p: i32, v: f32) -> i32",
                "std/std_f32.pico",
            ),
        };
        let fmt = name.starts_with("fmt") || name.starts_with("pps_fmt");
        let (user, ing) = if fmt { ("format", "formatting") } else { ("print", "printing") };
        let (params, r, target) = match self.syms.get(name).copied() {
            Some(Sym::Func(i)) => {
                self.func_sig(i)?;
                (self.funcs[i].params.clone(), self.funcs[i].ret.clone(), Ok(i))
            }
            Some(Sym::Extern(i)) => (self.externs[i].params.clone(), self.externs[i].ret.clone(), Err(i)),
            _ => return err(pos, format!("{ing} this needs '{decl}' (pass {file} to the compiler)")),
        };
        if params != want || r != ret {
            return err(pos, format!("'{name}' must be declared as '{decl}' to be used by {user}"));
        }
        Ok(match target {
            Ok(i) => {
                self.note_use(i);
                TE::Call(self.fidx(i), args)
            }
            Err(i) => TE::CallN(self.native_id(i, pos)?, args, ret),
        })
    }

    /// グローバルの集約型の中の位置（a、a[i]、a.f の組み合わせ）
    fn place(&mut self, e: &Expr) -> Res<(Place, Ty)> {
        if let Some(r) = self.ref_place(e)? {
            return Ok(r);
        }
        match &e.kind {
            ExprKind::Paren(x) => self.place(x),
            ExprKind::Deref(x) => match self.ref_place(x)? {
                Some(r) => Ok(r),
                None => err(e.pos, "only a reference can be dereferenced with '*'"),
            },
            ExprKind::Index(b, i) if self.slice_expr(b)?.is_some() => {
                let (x, el, m) = self.slice_expr(b)?.unwrap();
                let (ti, tyi) = self.check(i, None)?;
                if !tyi.is_int() {
                    return err(i.pos, format!("array index must be an integer, found {}", self.tn(&tyi)));
                }
                let size = self.size_of(&el);
                let p = match x {
                    TE::Pair(r, n) if simple(&r) && simple(&n) => {
                        let mut p = Place::dyn_(*r, !m);
                        p.steps.push(Step::IndexV(ti, *n, size));
                        p
                    }
                    x => Place::dyn_(TE::IdxP(Box::new(x), Box::new(ti), size), !m),
                };
                Ok((p, el))
            }
            ExprKind::Ident(n) => match self.lookup_at(n, e.pos) {
                None => err(e.pos, format!("unknown name '{n}'{}", self.suggest(n))),
                Some(Found::Sym(Sym::Global(_))) if self.const_ctx => err(e.pos, format!("'{n}' is not a constant")),
                Some(Found::Sym(Sym::Global(i))) => match (&self.globals[i].loc, &self.globals[i].ty) {
                    (GLoc::Mem(off), Some(t)) => Ok((Place::stat(*off), t.clone())),
                    _ => err(e.pos, format!("'{n}' is not an array or struct")),
                },
                Some(Found::Sym(Sym::Const(i))) => match self.const_val(i)? {
                    CVal::Rom(t, base) => Ok((Place::stat(base), t)),
                    _ => err(e.pos, format!("'{n}' is not an array or struct")),
                },
                Some(Found::Frame(off, t)) => Ok((Place::frame(off), t)),
                Some(_) => err(e.pos, format!("'{n}' is not an array or struct")),
            },
            ExprKind::Index(b, i) => {
                let (mut p, t) = self.place(b)?;
                let Ty::Arr(elem, n) = t else {
                    return err(e.pos, format!("cannot index into a value of type {}", self.tn(&t)));
                };
                let (ti, tyi) = self.check(i, None)?;
                if !tyi.is_int() {
                    return err(i.pos, format!("array index must be an integer, found {}", self.tn(&tyi)));
                }
                let size = self.size_of(&elem);
                match ti {
                    // 定数の添字は範囲をここで確かめ、BCHK を省く（DESIGN.md §4.5）
                    TE::Const(v) => {
                        if v >= n {
                            return err(
                                i.pos,
                                format!("index {} is out of bounds for an array of length {n}", cell_value(&tyi, v)),
                            );
                        }
                        p.steps.push(Step::Off(v * size));
                    }
                    ti => p.steps.push(Step::Index(ti, n, size)),
                }
                Ok((p, *elem))
            }
            ExprKind::Field(b, f) => {
                let (mut p, t) = self.place(b)?;
                let Ty::Struct(si) = t else {
                    return err(e.pos, format!("type {} has no fields", self.tn(&t)));
                };
                let Some((_, ft, off)) = self.structs[si].fields.iter().find(|(n, _, _)| n == f).cloned() else {
                    return err(e.pos, format!("struct {} has no field '{f}'", self.tn(&t)));
                };
                self.note_field(si, f, e.pos, true);
                p.steps.push(Step::Off(off));
                Ok((p, ft))
            }
            _ if is_lit(e) => err(e.pos, "an array or struct literal cannot be indexed or used as a value here"),
            _ => err(e.pos, "expression is not an array or struct"),
        }
    }

    fn lvalue(&mut self, e: &Expr) -> Res<LV> {
        match &e.kind {
            ExprKind::Paren(x) => self.lvalue(x),
            ExprKind::Ident(n) => match self.lookup_at(n, e.pos) {
                None => err(e.pos, format!("unknown name '{n}'{}", self.suggest(n))),
                Some(Found::Local(s, _)) if self.local_ro(s) => {
                    err(e.pos, format!("cannot assign to loop variable '{n}'"))
                }
                Some(Found::Local(s, t)) => Ok(LV::Local(s, t)),
                Some(Found::Frame(off, t)) => Ok(LV::Mem(Place::frame(off), t)),
                Some(Found::Sym(Sym::Global(i))) => match (&self.globals[i].loc, self.globals[i].ty.clone()) {
                    (_, None) => err(e.pos, format!("the type of '{n}' is not known here; give it a type")),
                    (GLoc::Cell(_), Some(t)) => Ok(LV::Global(i, t)),
                    (GLoc::Mem(off), Some(t)) => Ok(LV::Mem(Place::stat(*off), t)),
                },
                Some(Found::Sym(Sym::Const(_))) => err(e.pos, format!("cannot assign to constant '{n}'")),
                Some(_) => err(e.pos, format!("cannot assign to '{n}'")),
            },
            ExprKind::Field(b, f) if f == "len" && self.slice_of(b)?.is_some() => {
                err(e.pos, "cannot assign to the length of a slice")
            }
            ExprKind::Index(..) | ExprKind::Field(..) | ExprKind::Deref(..) => {
                let (p, t) = self.place(e)?;
                if p.ro {
                    return err(e.pos, Self::ro_msg(&p));
                }
                Ok(LV::Mem(p, t))
            }
            _ => err(e.pos, "cannot assign to this expression"),
        }
    }

    fn local_ro(&self, slot: u8) -> bool {
        let fx = self.fx.as_ref().unwrap();
        fx.scopes
            .iter()
            .rev()
            .flatten()
            .find(|l| l.slot == slot && !l.name.is_empty() && l.frame.is_none())
            .is_some_and(|l| l.ro)
    }

    // ---- 文 ----

    fn em(&mut self) -> &mut Emitter {
        &mut self.fx.as_mut().unwrap().em
    }

    /// 関数のコードを作る。要素の番地の再利用（DESIGN.md §4.6）のため 2 回生成する：1 回目はすべての番地を
    /// 隠れローカルに残して、後で使われたものを調べ、2 回目は使われたものだけを残す（1 回しか使わない番地に
    /// TEEL を足さないため）。型検査の結果・文字列・ネイティブ番号は 1 回目と同じになる。
    ///
    /// 参照・スライスのローカル変数の由来（DESIGN.md §4.9）は文の順によらないので、1 回目を由来が変わらなくなるまで
    /// 繰り返す（由来は強くなるだけなので止まる。弱い由来で見つかったエラーは、強い由来でもエラー）。
    fn gen_fn(&mut self, fi: usize) -> Res<(Code, u8, u16)> {
        let mut origins = HashMap::new();
        let hits = loop {
            self.gen_fn_pass(fi, None, origins)?;
            let fx = self.fx.take().unwrap();
            origins = fx.origins;
            if !fx.origin_grew {
                break fx.site_hit;
            }
        };
        let r = self.gen_fn_pass(fi, Some(hits), origins)?;
        self.fx = None;
        Ok(r)
    }

    fn gen_fn_pass(
        &mut self,
        fi: usize,
        site_on: Option<Vec<bool>>,
        origins: HashMap<Pos, Origin>,
    ) -> Res<(Code, u8, u16)> {
        let d = &self.decls[self.funcs[fi].decl];
        let DeclKind::Fn { params, body, task, .. } = &d.kind else { unreachable!() };
        let mut fx = FnCtx::new(&d.name, self.funcs[fi].ret.clone());
        fx.task = *task;
        fx.site_on = site_on;
        fx.origins = origins;
        self.fx = Some(fx);
        for (p, t) in params.iter().zip(self.funcs[fi].params.clone()) {
            if self.fx.as_ref().unwrap().scopes[0].iter().any(|l| l.name == p.name) {
                return err(p.pos, format!("duplicate parameter '{}'", p.name));
            }
            if matches!(t, Ty::Ref(..) | Ty::Slice(..)) {
                // 引数の参照・スライスは、呼び出し側のローカルを指しているかもしれない
                self.note_origin(p.pos, Origin::Param);
                self.fx.as_mut().unwrap().origin_grew = false;
            }
            self.declare(&p.name, t, p.pos)?;
        }
        let n_args = self.fx.as_ref().unwrap().next as usize;
        self.em().begin_body(n_args);
        self.block(body)?;
        if self.fx.as_ref().unwrap().had_err {
            // 文のエラーは block が記録した
            return Err(Diag::cascade());
        }
        if self.em().reachable {
            if self.funcs[fi].ret.is_some() {
                return err(body.end, format!("function '{}' must return a value on every path", d.name));
            }
            self.em().op(op::RET);
        }
        let fx = self.fx.as_mut().unwrap();
        if fx.temp_overflow {
            return err(d.pos, "too many local variables (max 255 including parameters and temporaries)");
        }
        if fx.task && fx.frame_size != 0 {
            return err(d.pos, "a task cannot have local arrays or structs (its locals are saved at each yield)");
        }
        let code = fx.em.encode_lines().map_err(|m| Diag::new(d.pos, m))?;
        Ok((code, fx.max as u8, fx.frame_size as u16))
    }

    /// 隠れた関数 __str_eq(r1, n1, r2, n2) -> bool（DESIGN.md §4.8）：長さが同じで、バイトがすべて同じなら true
    ///   n1 != n2 なら false へ; i = 0; JMP cond; head: r1[i] != r2[i] なら false へ; i += 1; cond: i < n1 なら head へ;
    ///   true を返す; false: false を返す
    fn gen_str_eq(&mut self) -> Res<(Code, u8)> {
        let mut fx = FnCtx::new("__str_eq", Some(Ty::Bool));
        fx.next = 5;
        fx.max = 5;
        self.fx = Some(fx);
        let l = |i: u8| Box::new(TE::Local(i));
        let byte = |r: u8| {
            let a = TE::Bin(BinOp::Add, l(r), l(4), Ty::U32);
            TE::Load(Box::new(Place::dyn_(a, true)), Ty::U8)
        };
        let no = self.em().new_label();
        let head = self.em().new_label();
        let cond = self.em().new_label();
        self.gen_cond(&TE::Bin(BinOp::Ne, l(1), l(3), Ty::U32), no, true);
        self.em().op(op::PUSH_0);
        self.em().imm(op::STL, 4);
        self.jump(op::JMP, cond);
        self.place_loop_head(head, true);
        self.gen_cond(&TE::Bin(BinOp::Ne, Box::new(byte(0)), Box::new(byte(2)), Ty::U8), no, true);
        self.em().incl(4, 1);
        self.place_label(cond);
        self.gen_cond(&TE::Bin(BinOp::Lt, l(4), l(1), Ty::U32), head, true);
        self.em().op(op::PUSH_1);
        self.em().op(op::RET1);
        self.place_label(no);
        self.em().op(op::PUSH_0);
        self.em().op(op::RET1);
        let fx = self.fx.take().unwrap();
        let code = fx.em.encode_lines().map_err(|m| Diag::new(Pos::default(), m))?;
        Ok((code, 5))
    }

    /// フレーム領域に size バイトの場所を取る（4 バイト境界。場所は再利用しない。DESIGN.md §4.9）
    fn frame_alloc(&mut self, size: u32, pos: Pos) -> Res<u32> {
        let fx = self.fx.as_mut().unwrap();
        let off = fx.frame_size;
        let end = off as u64 + ((size as u64 + 3) & !3);
        if end > 0xFFFF {
            return err(
                pos,
                "local arrays, structs and literal temporaries use more than 65535 bytes in this function",
            );
        }
        fx.frame_size = end as u32;
        Ok(off)
    }

    /// フレーム領域の [off, off + size) を 0 で埋める（ループの中の宣言。size は 4 の倍数に切り上げて書く）
    fn zero_frame(&mut self, off: u32, size: u32) {
        let size = (size + 3) & !3;
        if size <= 32 {
            for k in (0..size).step_by(4) {
                self.push_base(off + k, true);
                self.em().op(op::PUSH_0);
                self.em().imm(op::ST32, 0);
            }
            return;
        }
        // t = LADDR off; head: *t = 0; t += 4; t < LADDR off + size なら head へ
        self.push_base(off, true);
        let (t, tt) = self.spill_top();
        let TE::Local(ts) = t else { unreachable!() };
        let head = self.em().new_label();
        self.place_loop_head(head, true);
        self.em().ldl(ts);
        self.em().op(op::PUSH_0);
        self.em().imm(op::ST32, 0);
        self.em().incl(ts, 4);
        self.wrote_local(ts);
        // 終わりの番地はフレームの外を指しうるので LADDR off + size（LADDR の off は frame_size より小さい）
        let end =
            TE::Bin(BinOp::Add, Box::new(TE::Addr(Box::new(Place::frame(off)))), Box::new(TE::Const(size)), Ty::U32);
        self.gen_cond(&TE::Bin(BinOp::Lt, Box::new(TE::Local(ts)), Box::new(end), Ty::U32), head, true);
        self.free_temp(tt);
    }

    // ---- エラーを重ねて出さない（DESIGN.md §5）----

    /// 名前がエラーになった宣言（トップレベル・ローカル変数）か
    fn is_bad(&self, n: &str) -> bool {
        self.bad_names.contains(n) || self.fx.as_ref().is_some_and(|fx| fx.bad_locals.contains(n))
    }

    /// 式・型の中に、エラーになった宣言の名前を使うところがあるか
    fn mentions_bad(&self, es: &[&Expr], ts: &[&TypeExpr]) -> bool {
        if self.bad_names.is_empty() && self.fx.as_ref().is_none_or(|fx| fx.bad_locals.is_empty()) {
            return false;
        }
        let mut names = Vec::new();
        for e in es {
            expr_names(e, &mut names);
        }
        for t in ts {
            type_names(t, &mut names);
        }
        names.iter().any(|n| self.is_bad(n))
    }

    /// 文（波かっこの中の文は除く：それぞれの文が報告する）がエラーになった宣言の名前を使うか
    fn stmt_mentions_bad(&self, s: &Stmt) -> bool {
        match &s.kind {
            StmtKind::Var { ty, init, .. } => {
                self.mentions_bad(&init.iter().collect::<Vec<_>>(), &ty.iter().collect::<Vec<_>>())
            }
            StmtKind::Assign { target, value, .. } => self.mentions_bad(&[target, value], &[]),
            StmtKind::Expr(e) | StmtKind::Return(Some(e)) => self.mentions_bad(&[e], &[]),
            StmtKind::If { cond, els, .. } => {
                self.mentions_bad(&[cond], &[]) || els.as_ref().is_some_and(|x| self.stmt_mentions_bad(x))
            }
            StmtKind::While { cond, .. } => self.mentions_bad(&[cond], &[]),
            StmtKind::For { start, end, .. } => self.mentions_bad(&[start, end], &[]),
            StmtKind::Labeled(_, _, inner) => self.stmt_mentions_bad(inner),
            StmtKind::Match { subject, arms, .. } => {
                let mut es = vec![subject];
                for a in arms {
                    for (p, _) in &a.pats {
                        match p {
                            Pat::Value(x) => es.push(x),
                            Pat::Range(x, y) => es.extend([x, y]),
                        }
                    }
                }
                self.mentions_bad(&es, &[])
            }
            _ => false,
        }
    }

    fn declare(&mut self, name: &str, ty: Ty, pos: Pos) -> Res<u8> {
        self.declare_at(name, ty, pos, pos)
    }

    /// pos はエラーの位置、name_pos は名前の位置（言語サーバー用）
    fn declare_at(&mut self, name: &str, ty: Ty, pos: Pos, name_pos: Pos) -> Res<u8> {
        if kw_type_name(name) {
            return err(pos, format!("'{name}' is a built-in type name"));
        }
        if BUILTINS.contains(&name) {
            return err(pos, format!("'{name}' is a built-in function"));
        }
        if self.lookup(name).is_some() {
            return err(pos, format!("'{name}' is already declared (shadowing is not allowed)"));
        }
        let fx = self.fx.as_mut().unwrap();
        let n = ty.cells();
        if fx.next + n > 255 {
            return err(pos, "too many local variables (max 255 including parameters)");
        }
        let slot = fx.next as u8;
        fx.next += n;
        fx.max = fx.max.max(fx.next);
        self.record(name_pos, name.len(), name_pos, format!("var {name}: {}", self.tn(&ty)));
        let fx = self.fx.as_mut().unwrap();
        fx.scopes.last_mut().unwrap().push(Local {
            name: name.to_string(),
            pos: name_pos,
            slot,
            ty,
            ro: false,
            frame: None,
        });
        Ok(slot)
    }

    fn block(&mut self, b: &Block) -> Res<()> {
        let fx = self.fx.as_mut().unwrap();
        fx.scopes.push(Vec::new());
        let saved = fx.next;
        let mut lead: Option<Vec<u8>> = None;
        for (k, s) in b.stmts.iter().enumerate() {
            let fx = self.fx.as_ref().unwrap();
            let (n_scopes, n_loops) = (fx.scopes.len(), fx.loops.len());
            // 続く print・println の文の先頭の文字列は、この文の print の最後の文字列にまとめて書く
            self.print_lead = lead.take();
            self.print_tail = if print_stmt(s).is_some() { b.stmts.get(k + 1).and_then(lead_lit) } else { None };
            let offered = self.print_tail.is_some();
            let r = self.stmt(s);
            if offered && self.print_tail.is_none() {
                // 足した（print が受け取った）ので、次の文の先頭から除く
                lead = b.stmts.get(k + 1).and_then(lead_lit);
            }
            self.print_tail = None;
            self.print_lead = None;
            if let Err(e) = r {
                // 文ごとに続ける（DESIGN.md §5）。エラーになった名前を使う文のエラーは出さない
                let fx = self.fx.as_mut().unwrap();
                fx.had_err = true;
                fx.scopes.truncate(n_scopes);
                fx.loops.truncate(n_loops);
                fx.next_label = None;
                let quiet = self.stmt_mentions_bad(s);
                if let StmtKind::Var { name, .. } = &s.kind {
                    self.fx.as_mut().unwrap().bad_locals.insert(name.clone());
                }
                self.report(if quiet { Diag::cascade() } else { e })?;
            }
        }
        let fx = self.fx.as_mut().unwrap();
        fx.scopes.pop();
        fx.next = saved;
        // スコープを抜けたローカル（添字・隠れローカル）を使う番地は捨てる
        fx.cache.retain(|e| (e.slot as u32) < saved && (e.idx as u32) < saved);
        Ok(())
    }

    // ---- ラベルと、要素の番地の再利用 ----

    /// ジャンプを出す。前方のラベルなら、今の cache をそのラベルの合流に加える
    fn jump(&mut self, o: u8, l: usize) {
        let fx = self.fx.as_mut().unwrap();
        if fx.em.reachable && !fx.em.is_placed(l) {
            let snap = fx.cache.clone();
            let merged = match fx.label_cache.remove(&l) {
                Some(prev) => cache_meet(&prev, &snap),
                None => snap,
            };
            fx.label_cache.insert(l, merged);
        }
        fx.em.jump(o, l);
    }

    /// TSWITCH。飛び先がすべて前方なので、今の cache をそれぞれの合流に加える
    fn switch(&mut self, default: usize, targets: Vec<usize>) {
        let fx = self.fx.as_mut().unwrap();
        if fx.em.reachable {
            let mut ls = targets.clone();
            ls.push(default);
            ls.sort_unstable();
            ls.dedup();
            for l in ls {
                let snap = fx.cache.clone();
                let merged = match fx.label_cache.remove(&l) {
                    Some(prev) => cache_meet(&prev, &snap),
                    None => snap,
                };
                fx.label_cache.insert(l, merged);
            }
        }
        fx.em.switch(default, targets);
    }

    /// 前方のジャンプの先のラベルを置く。cache は、ここに来るすべての経路で使える番地だけにする
    fn place_label(&mut self, l: usize) {
        let fx = self.fx.as_mut().unwrap();
        let fall = fx.em.reachable;
        let incoming = fx.label_cache.remove(&l);
        fx.em.place(l);
        let next = fx.next;
        let mut c = match (fall, incoming) {
            (true, Some(s)) => cache_meet(&fx.cache, &s),
            (true, None) => std::mem::take(&mut fx.cache),
            (false, Some(s)) => s,
            (false, None) => Vec::new(),
        };
        // ジャンプの後でスコープを抜けたローカルを使うものは捨てる
        c.retain(|e| (e.slot as u32) < next && (e.idx as u32) < next);
        fx.cache = c;
    }

    /// 後ろ向きのジャンプの先（ループの先頭）を置く。後から来る経路の状態は分からないので cache を空にする。
    /// reachable は、ループに入る前に届いていたかどうか（入口の JMP の後でも本体は届く）
    fn place_loop_head(&mut self, l: usize, reachable: bool) {
        let fx = self.fx.as_mut().unwrap();
        fx.em.place(l);
        fx.em.reachable = reachable;
        fx.cache.clear();
    }

    /// ローカル s に書いたので、s を添字に使う番地と、s に残した番地を捨てる
    fn wrote_local(&mut self, s: u8) {
        self.fx.as_mut().unwrap().cache.retain(|e| e.idx != s && e.slot != s);
    }

    /// base[idx] の番地が隠れローカルにあれば、その番号
    fn cache_find(&mut self, stat: u32, frame: bool, idx: u8, len: u32, size: u32) -> Option<u8> {
        let fx = self.fx.as_mut().unwrap();
        let e = fx
            .cache
            .iter()
            .find(|e| e.stat == stat && e.frame == frame && e.idx == idx && e.len == len && e.size == size)?;
        let (slot, site) = (e.slot, e.site);
        if fx.site_on.is_none() {
            fx.site_hit[site] = true;
        }
        Some(slot)
    }

    /// スタックトップの base[idx] の番地を、後で使うなら隠れローカルに残す（TEEL）
    fn cache_add(&mut self, stat: u32, frame: bool, idx: u8, len: u32, size: u32) {
        let fx = self.fx.as_mut().unwrap();
        let site = fx.sites;
        fx.sites += 1;
        let keep = match &fx.site_on {
            None => {
                fx.site_hit.push(false);
                true
            }
            Some(on) => on.get(site).copied().unwrap_or(false),
        };
        if !keep || fx.next >= 255 {
            return;
        }
        let slot = fx.next as u8;
        fx.next += 1;
        fx.max = fx.max.max(fx.next);
        fx.dirty[slot as usize] = true;
        fx.scopes.last_mut().unwrap().push(Local {
            name: String::new(),
            pos: Pos::default(),
            slot,
            ty: Ty::U32,
            ro: false,
            frame: None,
        });
        fx.cache.push(AddrCache { stat, frame, idx, len, size, slot, site });
        fx.em.imm(op::TEEL, slot as i64);
    }

    /// 条件 c が jump_if のときに l へジャンプし、そうでなければ次へ進むコードを出す（値を積まない）。
    /// `&&`・`||`・`!` はジャンプに直し、`x == 0`・`x != 0` は EQZ を使わずに JZ・JNZ にする
    fn gen_cond(&mut self, c: &TE, l: usize, jump_if: bool) {
        match c {
            TE::Const(v) => {
                if (*v != 0) == jump_if {
                    self.jump(op::JMP, l);
                }
            }
            TE::Not(x) => self.gen_cond(x, l, !jump_if),
            TE::AndAnd(a, b) | TE::OrOr(a, b) => {
                // a && b は「a が偽なら全体が偽」、a || b は「a が真なら全体が真」
                let and = matches!(c, TE::AndAnd(..));
                if jump_if != and {
                    // a で決まる側がジャンプ先と同じ：a でも b でも l へ
                    self.gen_cond(a, l, jump_if);
                    self.gen_cond(b, l, jump_if);
                } else {
                    let skip = self.em().new_label();
                    self.gen_cond(a, skip, !jump_if);
                    self.gen_cond(b, l, jump_if);
                    self.place_label(skip);
                }
            }
            TE::Bin(o @ (BinOp::Eq | BinOp::Ne), a, b, t) if *t != Ty::F32 && matches!(**b, TE::Const(0)) => {
                self.gen(a);
                let nz = (*o == BinOp::Ne) == jump_if;
                self.jump(if nz { op::JNZ } else { op::JZ }, l);
            }
            // 整数の比較は比較＋分岐（BR_*）。偽で飛ぶときは逆の条件にする
            TE::Bin(o @ (BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge), a, b, t)
                if *t != Ty::F32 =>
            {
                let o = if jump_if {
                    *o
                } else {
                    match o {
                        BinOp::Eq => BinOp::Ne,
                        BinOp::Ne => BinOp::Eq,
                        BinOp::Lt => BinOp::Ge,
                        BinOp::Le => BinOp::Gt,
                        BinOp::Gt => BinOp::Le,
                        _ => BinOp::Lt,
                    }
                };
                self.gen(a);
                self.gen(b);
                self.jump(crate::emit::br_of_cmp(cmp_op(o, t.is_signed())), l);
            }
            _ => {
                self.gen(c);
                self.jump(if jump_if { op::JNZ } else { op::JZ }, l);
            }
        }
    }

    fn cond(&mut self, e: &Expr) -> Res<TE> {
        let (te, t) = self.check(e, Some(&Ty::Bool))?;
        if t != Ty::Bool {
            return err(e.pos, format!("condition must be bool, found {}", self.tn(&t)));
        }
        Ok(te)
    }

    /// 文。式の中の `?` は、その文の先頭で評価して取っておく（DESIGN.md §10.13）
    fn stmt(&mut self, s: &Stmt) -> Res<()> {
        if stmt_has_try(s) {
            self.em().mark(s.pos);
            let mut s2 = s.clone();
            self.hoist_stmt(&mut s2)?;
            return self.stmt_core(&s2);
        }
        self.stmt_core(s)
    }

    fn hoist_stmt(&mut self, s: &mut Stmt) -> Res<()> {
        match &mut s.kind {
            StmtKind::Var { init: Some(e), .. } => self.hoist(e, false),
            StmtKind::Assign { target, value, .. } => {
                self.hoist(value, false)?;
                self.hoist(target, false)
            }
            StmtKind::Expr(e) => self.hoist(e, false),
            StmtKind::Return(Some(e)) => self.hoist(e, false),
            StmtKind::If { cond, .. } => self.hoist(cond, false),
            StmtKind::Match { subject, .. } => self.hoist(subject, false),
            StmtKind::For { start, end, .. } => {
                self.hoist(start, false)?;
                self.hoist(end, false)
            }
            StmtKind::While { cond, .. } if expr_has_try(cond) => {
                err(cond.pos, "'?' cannot be used in a while condition (assign it to a variable inside the loop)")
            }
            _ => Ok(()),
        }
    }

    /// e の中の `?` を、出てくる順に評価して Hidden に置き換える。&& や || の右側・if 式の枝の中では使えない（評価されない
    /// ことがあるため）
    fn hoist(&mut self, e: &mut Expr, cond: bool) -> Res<()> {
        match &mut e.kind {
            ExprKind::Try(inner) => {
                if cond {
                    return err(
                        e.pos,
                        "'?' cannot be used in the right side of && or ||, or in a branch of an if expression",
                    );
                }
                self.hoist(inner, false)?;
                let pos = e.pos;
                let idx = self.hoist_one(inner, pos)?;
                e.kind = ExprKind::Hidden(idx);
                Ok(())
            }
            ExprKind::Unary(_, x)
            | ExprKind::Cast(x, _)
            | ExprKind::Field(x, _)
            | ExprKind::Paren(x)
            | ExprKind::Ref(x, _)
            | ExprKind::Deref(x) => self.hoist(x, cond),
            ExprKind::Binary(o, a, b) => {
                self.hoist(a, cond)?;
                self.hoist(b, cond || matches!(o, BinOp::AndAnd | BinOp::OrOr))
            }
            ExprKind::Index(a, b) | ExprKind::ArrayRep(a, b) => {
                self.hoist(a, cond)?;
                self.hoist(b, cond)
            }
            ExprKind::Range(x, a, b) => {
                self.hoist(x, cond)?;
                for y in a.iter_mut().chain(b.iter_mut()) {
                    self.hoist(y, cond)?;
                }
                Ok(())
            }
            ExprKind::Call(_, args) | ExprKind::ArrayLit(args) => args.iter_mut().try_for_each(|a| self.hoist(a, cond)),
            ExprKind::CallV(f, args) => {
                self.hoist(f, cond)?;
                args.iter_mut().try_for_each(|a| self.hoist(a, cond))
            }
            ExprKind::StructLit(_, fs) => fs.iter_mut().try_for_each(|(_, _, x)| self.hoist(x, cond)),
            ExprKind::If(c, a, b) => {
                self.hoist(c, cond)?;
                self.hoist(a, true)?;
                self.hoist(b, true)
            }
            ExprKind::FStr(ps) => ps.iter_mut().try_for_each(|p| match p {
                FPartE::Expr(x, _) => self.hoist(x, cond),
                _ => Ok(()),
            }),
            _ => Ok(()),
        }
    }

    /// `inner?` を 1 つ：inner を評価し、Err ならその場で Err を返す。Ok の値を hidden_vals に置いて番号を返す
    fn hoist_one(&mut self, inner: &Expr, pos: Pos) -> Res<usize> {
        let (te, ty) = self.check(inner, None)?;
        let Ty::Result(t, e) = &ty else {
            return err(pos, format!("'?' needs a Result, found {}", self.tn(&ty)));
        };
        let fx = self.fx.as_ref().unwrap();
        match &fx.ret {
            Some(Ty::Result(_, e2)) if e2 == e => {}
            Some(Ty::Result(_, e2)) => {
                let (a, b) = (self.tn(e), self.tn(e2));
                return err(
                    pos,
                    format!("'?' passes the error on, but the error types differ: {a} and the function's {b}"),
                );
            }
            _ => return err(pos, "'?' can only be used in a function that returns a Result"),
        }
        let (tag, val, _temps) = self.spill_pair(&te);
        let ok = self.em().new_label();
        let c = TE::Bin(BinOp::Eq, Box::new(tag), Box::new(TE::Const(0)), Ty::U32);
        self.gen_cond(&c, ok, true);
        self.gen(&TE::Pair(Box::new(TE::Const(1)), Box::new(val.clone())));
        self.em().op(op::RET2);
        self.place_label(ok);
        self.hidden_vals.push((val, (**t).clone()));
        Ok(self.hidden_vals.len() - 1)
    }

    fn stmt_core(&mut self, s: &Stmt) -> Res<()> {
        self.em().mark(s.pos);
        match &s.kind {
            StmtKind::Var { name, name_pos, ty, init } => {
                let want = match ty {
                    Some(t) => {
                        let t = self.resolve_ty(t)?;
                        if !t.is_value() && !t.is_aggregate() {
                            return err(s.pos, self.not_local_msg(&t, "local variable"));
                        }
                        // 1 セルの参照には空にあたる値がない（スライス・str は空で始まる。DESIGN.md §4.8）
                        if init.is_none() && (self.has_ref(&t) || matches!(t, Ty::Result(..))) {
                            return err(s.pos, format!("a variable of type {} needs an initial value", self.tn(&t)));
                        }
                        Some(t)
                    }
                    None => None,
                };
                // ローカルの配列・構造体（フレーム領域。DESIGN.md §4.9）
                let agg = match (&want, init) {
                    (Some(t), _) if t.is_aggregate() => Some(t.clone()),
                    (None, Some(e)) => self.infer_agg(e)?,
                    _ => None,
                };
                if let Some(t) = agg {
                    return self.local_agg(name, *name_pos, s.pos, t, init.as_ref());
                }
                let init = match init {
                    Some(e) => {
                        let (te, t) = self.check(e, want.as_ref())?;
                        let te = match &want {
                            Some(w) => self.conv(w, te, &t, e.pos)?,
                            None if !t.is_value() => return err(e.pos, self.not_local_msg(&t, "local variable")),
                            None => te,
                        };
                        Some((te, t))
                    }
                    None => None,
                };
                let t = want.or_else(|| init.as_ref().map(|i| i.1.clone())).unwrap();
                let cells = t.cells();
                if let (Some((te, _)), Ty::Ref(..) | Ty::Slice(..)) = (&init, &t) {
                    let o = self.te_origin(te);
                    self.note_origin(*name_pos, o);
                }
                let slot = self.declare_at(name, t, s.pos, *name_pos)?;
                let fx = self.fx.as_mut().unwrap();
                let reinit = (0..cells).any(|k| fx.dirty[(slot as u32 + k) as usize]) || !fx.loops.is_empty();
                for k in 0..cells {
                    fx.dirty[(slot as u32 + k) as usize] = true;
                }
                match init {
                    Some((te, _)) => {
                        self.gen(&te);
                        if cells == 2 {
                            self.em().imm(op::STL, (slot + 1) as i64);
                            self.wrote_local(slot + 1);
                        }
                        self.em().imm(op::STL, slot as i64);
                    }
                    // 初期化なしは 0（スライスは空。番号の再利用やループの2周目に備えて書き直す）
                    None if reinit => {
                        for k in (0..cells as u8).rev() {
                            self.em().op(op::PUSH_0);
                            self.em().imm(op::STL, (slot + k) as i64);
                            self.wrote_local(slot + k);
                        }
                    }
                    None => {}
                }
                self.wrote_local(slot);
            }
            StmtKind::Assign { target, op: aop, value } => self.assign(target, *aop, value, s.pos)?,
            StmtKind::Expr(e) => {
                let (te, r) = match &e.kind {
                    ExprKind::Call(n, args) => self.call(n, args, e.pos, None)?,
                    ExprKind::CallV(f, args) => self.call_value(f, args, e.pos)?,
                    _ => return err(e.pos, "this expression cannot be used as a statement (only calls can)"),
                };
                self.gen(&te);
                for _ in 0..r.map_or(0, |t| t.cells()) {
                    self.em().op(op::DROP);
                }
            }
            StmtKind::If { cond, then, els } => {
                let c = self.cond(cond)?;
                if let TE::Const(v) = c {
                    // 条件が定数なら通らない側のコードを出さない（型検査はする）
                    let r0 = self.em().reachable;
                    if v == 0 {
                        self.em().reachable = false;
                    }
                    self.block(then)?;
                    let r_then = self.em().reachable;
                    self.em().reachable = v == 0 && r0;
                    if let Some(e) = els {
                        self.stmt(e)?;
                    }
                    let r_else = self.em().reachable;
                    self.em().reachable = if v == 1 { r_then } else { r_else };
                    return Ok(());
                }
                let l_else = self.em().new_label();
                self.gen_cond(&c, l_else, false);
                self.block(then)?;
                match els {
                    Some(e) => {
                        let l_end = self.em().new_label();
                        self.jump(op::JMP, l_end);
                        self.place_label(l_else);
                        self.stmt(e)?;
                        self.place_label(l_end);
                    }
                    None => self.place_label(l_else),
                }
            }
            StmtKind::While { cond, body } => {
                let c = self.cond(cond)?;
                let head = self.em().new_label();
                let end = self.em().new_label();
                let r0 = self.em().reachable;
                if matches!(c, TE::Const(1)) {
                    self.place_loop_head(head, r0);
                    self.loop_body(body, end, head)?;
                    self.jump(op::JMP, head);
                } else {
                    // 条件を末尾に置く（1 周のジャンプを 1 回にする）：JMP cond; head: 本体; cond: 真なら head へ
                    let l_cond = self.em().new_label();
                    self.jump(op::JMP, l_cond);
                    self.place_loop_head(head, r0);
                    self.loop_body(body, end, l_cond)?;
                    self.place_label(l_cond);
                    self.em().mark(expr_start(cond));
                    self.gen_cond(&c, head, true);
                }
                self.place_label(end);
            }
            StmtKind::Loop(body) => {
                let head = self.em().new_label();
                let end = self.em().new_label();
                let r0 = self.em().reachable;
                self.place_loop_head(head, r0);
                self.loop_body(body, end, head)?;
                self.jump(op::JMP, head);
                self.place_label(end);
            }
            StmtKind::Match { subject, arms, els } => self.match_stmt(subject, arms, els.as_ref(), s.pos)?,
            StmtKind::For { var, var_pos, start, end, inclusive, body } => {
                self.for_stmt(var, *var_pos, start, end, *inclusive, body)?;
            }
            StmtKind::Break(label) | StmtKind::Continue(label) => {
                let is_break = matches!(s.kind, StmtKind::Break(_));
                let w = if is_break { "break" } else { "continue" };
                let loops = &self.fx.as_ref().unwrap().loops;
                let found = match label {
                    None => loops.last(),
                    Some((name, _)) => loops.iter().rev().find(|l| l.2.as_deref() == Some(name.as_str())),
                };
                let Some(&(brk, cont, _)) = found else {
                    return match label {
                        None => err(s.pos, format!("'{w}' outside of a loop")),
                        Some((name, p)) => err(*p, format!("no enclosing loop has the label '{name}'")),
                    };
                };
                let l = if is_break { brk } else { cont };
                self.jump(op::JMP, l);
            }
            StmtKind::Labeled(name, pos, inner) => {
                let fx = self.fx.as_mut().unwrap();
                if fx.loops.iter().any(|l| l.2.as_deref() == Some(name.as_str())) {
                    return err(*pos, format!("the label '{name}' is already used by an enclosing loop"));
                }
                fx.next_label = Some(name.clone());
                self.stmt(inner)?;
            }
            StmtKind::Return(v) => {
                let fx = self.fx.as_ref().unwrap();
                let (ret, name) = (fx.ret.clone(), fx.name.clone());
                match (v, ret) {
                    (None, None) => self.em().op(op::RET),
                    (Some(e), Some(t)) => {
                        let (te, et) = self.check(e, Some(&t))?;
                        let te = self.conv(&t, te, &et, e.pos)?;
                        // ローカルを指す参照・スライスは返せない（DESIGN.md §4.9）
                        if matches!(t, Ty::Ref(..) | Ty::Slice(..)) && self.te_origin(&te) == Origin::Local {
                            return err(
                                expr_start(e),
                                "cannot return a reference to a local array or struct (it would not outlive the function)",
                            );
                        }
                        self.gen(&te);
                        self.em().op(if t.cells() == 2 { op::RET2 } else { op::RET1 });
                    }
                    (Some(e), None) => return err(e.pos, format!("function '{name}' does not return a value")),
                    (None, Some(t)) => {
                        return err(s.pos, format!("function '{name}' must return a value of type {}", self.tn(&t)))
                    }
                }
            }
            StmtKind::Yield => {
                if !self.fx.as_ref().unwrap().task {
                    return err(s.pos, "'yield' is only allowed directly in the body of a task");
                }
                self.em().op(op::YIELD);
            }
            StmtKind::Block(b) => self.block(b)?,
        }
        Ok(())
    }

    /// ローカルの配列・構造体の宣言（DESIGN.md §4.9）。初期値はリテラルか、同じ型の集約型の場所
    fn local_agg(&mut self, name: &str, name_pos: Pos, pos: Pos, t: Ty, init: Option<&Expr>) -> Res<()> {
        if kw_type_name(name) {
            return err(pos, format!("'{name}' is a built-in type name"));
        }
        if BUILTINS.contains(&name) {
            return err(pos, format!("'{name}' is a built-in function"));
        }
        if self.lookup(name).is_some() {
            return err(pos, format!("'{name}' is already declared (shadowing is not allowed)"));
        }
        let size = self.size_of(&t);
        // 初期値は名前を見えるようにする前に書く（初期値の中では、まだ宣言していない）
        let off = self.frame_alloc(size, pos)?;
        let dst = Place::frame(off);
        // ループの外なら場所は 0 で始まる（関数に入るときに 0 で埋まる）。ループの中は宣言のたびに書き直す
        let fresh = self.fx.as_ref().unwrap().loops.is_empty();
        match init {
            Some(e) => self.store_agg(&dst, &t, e, fresh)?,
            None if !fresh => self.zero_frame(off, size),
            None => {}
        }
        self.record(name_pos, name.len(), name_pos, format!("var {name}: {}", self.tn(&t)));
        let fx = self.fx.as_mut().unwrap();
        fx.scopes.last_mut().unwrap().push(Local {
            name: name.to_string(),
            pos: name_pos,
            slot: u8::MAX,
            ty: t,
            ro: false,
            frame: Some(off),
        });
        Ok(())
    }

    /// `var x = e` の e が集約型の値（リテラル・集約型の変数・要素・フィールド・`*r`）なら、その型
    fn infer_agg(&mut self, e: &Expr) -> Res<Option<Ty>> {
        Ok(match &e.kind {
            ExprKind::Paren(x) => self.infer_agg(x)?,
            ExprKind::StructLit(name, _) => match self.syms.get(name) {
                Some(Sym::Struct(i)) => Some(Ty::Struct(*i)),
                _ => return err(e.pos, format!("'{name}' is not a struct")),
            },
            ExprKind::ArrayLit(es) => {
                let Some(first) = es.first() else {
                    return err(e.pos, "an empty array literal needs its type written");
                };
                let el = self.infer_elem(first)?;
                Some(self.arr_ty(el, es.len() as i64, e.pos)?)
            }
            ExprKind::ArrayRep(x, n) => {
                let el = self.infer_elem(x)?;
                let n = self.const_int(n)?;
                Some(self.arr_ty(el, n, e.pos)?)
            }
            ExprKind::Ident(n) => match self.lookup(n) {
                Some(Found::Frame(_, t)) => Some(t),
                Some(Found::Sym(Sym::Global(i))) if !self.const_ctx => {
                    match (&self.globals[i].loc, &self.globals[i].ty) {
                        (GLoc::Mem(_), Some(t)) => Some(t.clone()),
                        _ => None,
                    }
                }
                Some(Found::Sym(Sym::Const(i))) => match self.const_val(i)? {
                    CVal::Rom(t, _) => Some(t),
                    _ => None,
                },
                _ => None,
            },
            ExprKind::Index(..) | ExprKind::Field(..) => match self.static_place_ty(e)? {
                Some(t) if t.is_aggregate() => Some(t),
                _ => None,
            },
            ExprKind::Deref(x) => self.ref_place(x)?.map(|(_, t)| t),
            _ => None,
        })
    }

    /// 型を書かない配列リテラルの要素の型（最初の要素から。整数のリテラルは i32）
    fn infer_elem(&mut self, x: &Expr) -> Res<Ty> {
        if let Some(t) = self.infer_agg(x)? {
            return Ok(t);
        }
        let (_, t) = self.check(x, None)?;
        if matches!(t, Ty::Ref(..)) {
            return err(x.pos, "arrays of references are not allowed (slices and str are allowed)");
        }
        Ok(t)
    }

    /// [el; n] の型（大きさを確かめる）
    fn arr_ty(&self, el: Ty, n: i64, pos: Pos) -> Res<Ty> {
        if n < 1 {
            return err(pos, "array length must be at least 1");
        }
        let size = (self.size_of(&el) as i64).checked_mul(n);
        if n > 0x7FFF_FFFF || size.is_none_or(|z| z > 0x7FFF_FFFF) {
            return err(pos, "array is too large (max 2147483647 bytes)");
        }
        Ok(Ty::Arr(Box::new(el), n as u32))
    }

    // ---- 参照・スライスの由来（DESIGN.md §4.9）----

    /// 型付きの式の値（参照・スライス）の由来
    fn te_origin(&self, te: &TE) -> Origin {
        match te {
            TE::Local(s) => self.slot_origin(*s),
            TE::Pair(r, _) | TE::IdxP(r, ..) | TE::Range(r, ..) => self.te_origin(r),
            TE::Addr(p) => self.place_origin(p),
            TE::FrameLit(..) => Origin::Local,
            TE::Format(buf, _) => self.te_origin(buf),
            TE::Call(_, args) | TE::CallI(_, args, ..) => {
                args.iter().map(|a| self.te_origin(a)).max().unwrap_or(Origin::Static)
            }
            TE::Select(_, a, b) => self.te_origin(a).max(self.te_origin(b)),
            _ => Origin::Static,
        }
    }

    /// 位置（の先頭の ref）の由来
    fn place_origin(&self, p: &Place) -> Origin {
        let o = match &p.base {
            Base::Static(_) => Origin::Static,
            Base::Frame(_) => Origin::Local,
            Base::Dyn(te) => self.te_origin(te),
        };
        // 添字の式は由来に関係しない（番地の先頭がどこを指すかだけ）
        o
    }

    /// ローカル変数（番号）の由来：引数は Param、変数は入れた値のうちいちばん強いもの
    fn slot_origin(&self, s: u8) -> Origin {
        let fx = self.fx.as_ref().unwrap();
        match self.slot_pos(s) {
            Some(p) => fx.origins.get(&p).copied().unwrap_or(Origin::Static),
            None => Origin::Static,
        }
    }

    /// ローカル変数（番号）の宣言の位置
    fn slot_pos(&self, s: u8) -> Option<Pos> {
        let fx = self.fx.as_ref().unwrap();
        fx.scopes.iter().rev().flatten().find(|l| l.slot == s && l.frame.is_none() && !l.name.is_empty()).map(|l| l.pos)
    }

    /// ローカル変数（宣言の位置）に由来 o の値を入れる。強くなったら関数を作り直す
    fn note_origin(&mut self, pos: Pos, o: Origin) {
        let fx = self.fx.as_mut().unwrap();
        let cur = fx.origins.get(&pos).copied().unwrap_or(Origin::Static);
        if o > cur {
            fx.origins.insert(pos, o);
            fx.origin_grew = true;
        }
    }

    /// グローバル・フィールド・要素に入れる参照・スライスは静的な値だけ（DESIGN.md §4.9）
    fn check_static(&self, te: &TE, pos: Pos) -> Res<()> {
        match self.te_origin(te) {
            Origin::Static => Ok(()),
            Origin::Param => err(
                pos,
                "cannot store a reference or slice parameter in a global variable, field or element (it may point to a local variable of the caller)",
            ),
            Origin::Local => err(
                pos,
                "cannot store a reference to a local array or struct in a global variable, field or element (it would outlive the function)",
            ),
        }
    }

    /// for i in a..b / a..=b（DESIGN.md §4.7）。i はループの中だけのローカルで、代入できない。
    /// a..b：     i = a; JMP cond; head: 本体; cont: i += 1; cond: i < b なら head へ
    /// a..=b：    i = a; JMP cond; head: 本体; cont: i == b なら end へ; i += 1; cond: i <= b なら head へ
    ///            （b が定数で型の最大値でなければ a..b+1 と同じにする）
    fn for_stmt(
        &mut self,
        var: &str,
        var_pos: Pos,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
        body: &Block,
    ) -> Res<()> {
        let ((ts, ty), (tend, tend_ty)) = self.check_pair(start, end, None)?;
        if ty != tend_ty {
            return err(end.pos, format!("mismatched types in range: {} and {}", self.tn(&ty), self.tn(&tend_ty)));
        }
        if !ty.is_int() {
            return err(start.pos, format!("range bounds must be integers, found {}", self.tn(&ty)));
        }
        let fx = self.fx.as_mut().unwrap();
        fx.scopes.push(Vec::new());
        let saved = fx.next;
        let slot = self.declare(var, ty.clone(), var_pos)?;
        self.fx.as_mut().unwrap().scopes.last_mut().unwrap().last_mut().unwrap().ro = true;
        self.fx.as_mut().unwrap().dirty[slot as usize] = true;
        self.gen(&ts);
        self.em().imm(op::STL, slot as i64);
        self.wrote_local(slot);
        // 添字の検査を省けるか：始まりが 0 以上の定数で、終わりが定数か、ループの中で代入されないスライスのローカルの .len
        let lo_ok = matches!(ts, TE::Const(v) if cell_value(&ty, v) >= 0);
        let mut lb = None;
        if lo_ok {
            if let (TE::Const(v), false) = (&tend, inclusive) {
                lb = Some(LoopBound::Below(cell_value(&ty, *v).max(0) as u64));
            } else if let (TE::Const(v), true) = (&tend, inclusive) {
                let v = cell_value(&ty, *v);
                if v < ty.range().1 {
                    lb = Some(LoopBound::Below((v + 1).max(0) as u64));
                }
            } else if !inclusive {
                lb = self.len_bound(end, &tend, body)?.map(LoopBound::Len);
            }
        }
        let (mut bound, mut inclusive) = (tend, inclusive);
        match bound {
            TE::Const(v) => {
                if inclusive && cell_value(&ty, v) < ty.range().1 {
                    bound = TE::Const(normalize(&ty, v.wrapping_add(1)));
                    inclusive = false;
                }
            }
            _ => {
                // 終わりの値は 1 回だけ評価して、名前のないローカルに置く
                let fx = self.fx.as_mut().unwrap();
                if fx.next >= 255 {
                    return err(end.pos, "too many local variables (max 255 including parameters)");
                }
                let t = fx.next as u8;
                fx.next += 1;
                fx.max = fx.max.max(fx.next);
                fx.dirty[t as usize] = true;
                fx.scopes.last_mut().unwrap().push(Local {
                    name: String::new(),
                    pos: Pos::default(),
                    slot: t,
                    ty: ty.clone(),
                    ro: false,
                    frame: None,
                });
                self.gen(&bound);
                self.em().imm(op::STL, t as i64);
                self.wrote_local(t);
                bound = TE::Local(t);
            }
        }
        let head = self.em().new_label();
        let l_end = self.em().new_label();
        let cont = self.em().new_label();
        let l_cond = self.em().new_label();
        let r0 = self.em().reachable;
        self.jump(op::JMP, l_cond);
        self.place_loop_head(head, r0);
        if let Some(b) = lb {
            self.fx.as_mut().unwrap().loop_bounds.push((slot, b));
        }
        let r = self.loop_body(body, l_end, cont);
        if lb.is_some() {
            self.fx.as_mut().unwrap().loop_bounds.pop();
        }
        r?;
        self.place_label(cont);
        self.em().mark(var_pos);
        let i = || Box::new(TE::Local(slot));
        if inclusive {
            self.gen_cond(&TE::Bin(BinOp::Eq, i(), Box::new(bound.clone()), ty.clone()), l_end, true);
        }
        self.em().incl(slot, 1);
        self.wrote_local(slot);
        self.place_label(l_cond);
        let o = if inclusive { BinOp::Le } else { BinOp::Lt };
        self.gen_cond(&TE::Bin(o, i(), Box::new(bound), ty), head, true);
        self.place_label(l_end);
        let fx = self.fx.as_mut().unwrap();
        fx.scopes.pop();
        fx.next = saved;
        fx.cache.retain(|e| (e.slot as u32) < saved && (e.idx as u32) < saved);
        Ok(())
    }

    /// for の終わり end が、ループの中で代入されないスライスのローカル変数 X の X.len なら、
    /// その要素数のローカルの番号（tend はその値を読む式）
    fn len_bound(&mut self, end: &Expr, tend: &TE, body: &Block) -> Res<Option<u8>> {
        let mut e = end;
        while let ExprKind::Paren(x) = &e.kind {
            e = x;
        }
        let ExprKind::Field(x, f) = &e.kind else { return Ok(None) };
        if f != "len" {
            return Ok(None);
        }
        let mut x = &**x;
        while let ExprKind::Paren(y) = &x.kind {
            x = y;
        }
        let ExprKind::Ident(name) = &x.kind else { return Ok(None) };
        if !matches!(self.lookup(name), Some(Found::Local(..))) || assigns(&body.stmts, name) {
            return Ok(None);
        }
        Ok(match (self.slice_of(x)?, tend) {
            (Some((_, TE::Local(l), _, _)), TE::Local(t)) if l == *t => Some(l),
            _ => None,
        })
    }

    /// 添字 i（ローカル）が for の範囲から 0 以上 len 未満と分かるか
    fn index_in_range(&self, i: &TE, len: &TE) -> bool {
        let TE::Local(s) = i else { return false };
        let Some(&(_, b)) = self.fx.as_ref().unwrap().loop_bounds.iter().rev().find(|(k, _)| k == s) else {
            return false;
        };
        match (b, len) {
            (LoopBound::Below(v), TE::Const(n)) => v <= *n as u64,
            (LoopBound::Len(l), TE::Local(n)) => l == *n,
            _ => false,
        }
    }

    /// match のパターンの定数（対象の型の数としての値）
    fn pat_const(&mut self, e: &Expr, ty: &Ty) -> Res<i64> {
        let (te, t) = self.check(e, Some(ty))?;
        self.expect_ty(ty, &t, e.pos)?;
        match te {
            TE::Const(v) => Ok(cell_value(ty, v)),
            _ => err(e.pos, "a match pattern must be a constant"),
        }
    }

    /// match（DESIGN.md §4.7）。値が密なら TSWITCH、まばらなら比較＋分岐の連なり。
    /// 連なり：対象（定数・ローカルでなければ一時ローカルに置く）をパターンごとに比べて腕へ飛び、
    /// どれにも当たらなければ else（なければ終わり）へ。腕の本体はその後ろに並べる。
    /// 範囲 a..=b は (x - a) <= (b - a) を符号なしで比べる 1 回の比較にする。
    fn match_stmt(&mut self, subject: &Expr, arms: &[Arm], els: Option<&Block>, pos: Pos) -> Res<()> {
        let (ts, ty) = self.check(subject, None)?;
        if ty.is_bytes() {
            return self.match_str(ts, arms, els);
        }
        if !(ty.is_int() || ty == Ty::Bool || matches!(ty, Ty::Enum(..))) {
            return err(subject.pos, format!("match needs an integer, bool or enum value, found {}", self.tn(&ty)));
        }
        // パターン：(腕, 下限, 上限)
        let mut ivs: Vec<(usize, i64, i64)> = Vec::new();
        for (k, arm) in arms.iter().enumerate() {
            for (p, ppos) in &arm.pats {
                let (lo, hi) = match p {
                    Pat::Value(e) => {
                        let v = self.pat_const(e, &ty)?;
                        (v, v)
                    }
                    Pat::Range(a, b) => {
                        if !ty.is_int() {
                            return err(*ppos, "ranges are only allowed when matching integers");
                        }
                        let (lo, hi) = (self.pat_const(a, &ty)?, self.pat_const(b, &ty)?);
                        if lo > hi {
                            return err(*ppos, format!("empty range {lo}..={hi}"));
                        }
                        (lo, hi)
                    }
                };
                if ivs.iter().any(|&(_, a, b)| a <= hi && lo <= b) {
                    return err(*ppos, "this pattern overlaps an earlier pattern");
                }
                ivs.push((k, lo, hi));
            }
        }
        if let (None, Ty::Enum(i, _)) = (els, &ty) {
            for (name, v) in &self.enums[*i].vals {
                let v = cell_value(&ty, *v);
                if !ivs.iter().any(|&(_, a, b)| a <= v && v <= b) {
                    return err(
                        pos,
                        format!("match on {} does not cover '{name}' (add it or an 'else' arm)", self.tn(&ty)),
                    );
                }
            }
        }

        let arm_l: Vec<usize> = arms.iter().map(|_| self.em().new_label()).collect();
        let end = self.em().new_label();
        let else_l = if els.is_some() { self.em().new_label() } else { end };
        if ivs.is_empty() {
            // パターンがない：対象は評価する（呼び出しの副作用のため）
            if !matches!(ts, TE::Const(_) | TE::Local(_)) {
                self.gen(&ts);
                self.em().op(op::DROP);
            }
        } else {
            let lo = ivs.iter().map(|x| x.1).min().unwrap();
            let hi = ivs.iter().map(|x| x.2).max().unwrap();
            let span = hi - lo + 1;
            let chain: i64 = ivs.iter().map(|&(_, a, b)| if a == b { 5 } else { 7 }).sum::<i64>() + 3;
            let table = 4 + 2 * span + if lo != 0 { 2 } else { 0 };
            if ivs.len() >= 3 && span <= 255 && table <= chain {
                let x = if lo == 0 {
                    ts
                } else {
                    TE::Bin(BinOp::Sub, Box::new(ts), Box::new(TE::Const(lo as u32)), Ty::U32)
                };
                self.gen(&x);
                let targets = (lo..=hi)
                    .map(|v| ivs.iter().find(|&&(_, a, b)| a <= v && v <= b).map_or(else_l, |&(k, _, _)| arm_l[k]))
                    .collect();
                self.switch(else_l, targets);
            } else {
                let (x, tmp) = self.spill(&ts);
                let bx = || Box::new(x.clone());
                for &(k, a, b) in &ivs {
                    let c = if a == b {
                        TE::Bin(BinOp::Eq, bx(), Box::new(TE::Const(normalize(&ty, a as u32))), ty.clone())
                    } else {
                        let d = TE::Bin(BinOp::Sub, bx(), Box::new(TE::Const(a as u32)), Ty::U32);
                        TE::Bin(BinOp::Le, Box::new(d), Box::new(TE::Const((b - a) as u32)), Ty::U32)
                    };
                    self.gen_cond(&c, arm_l[k], true);
                }
                self.free_temp(tmp);
                self.jump(op::JMP, else_l);
            }
        }
        let n = arms.len();
        for (k, arm) in arms.iter().enumerate() {
            self.place_label(arm_l[k]);
            self.block(&arm.body)?;
            if k + 1 < n || els.is_some() {
                self.jump(op::JMP, end);
            }
        }
        if let Some(b) = els {
            self.place_label(else_l);
            self.block(b)?;
        }
        self.place_label(end);
        Ok(())
    }

    /// str の match（DESIGN.md §4.8）：パターンは文字列リテラル。対象を一時ローカルに置き、
    /// パターンごとに __str_eq で比べて腕へ飛ぶ
    fn match_str(&mut self, ts: TE, arms: &[Arm], els: Option<&Block>) -> Res<()> {
        let mut pats: Vec<(usize, TE)> = Vec::new();
        let mut seen: Vec<&[u8]> = Vec::new();
        for (k, arm) in arms.iter().enumerate() {
            for (p, ppos) in &arm.pats {
                let Pat::Value(e) = p else {
                    return err(*ppos, "ranges are only allowed when matching integers");
                };
                let Some(lit) = str_lit_of(e) else {
                    return err(e.pos, "a match pattern for str must be a string literal");
                };
                if seen.contains(&lit) {
                    return err(*ppos, "this pattern repeats an earlier pattern");
                }
                seen.push(lit);
                pats.push((k, self.str_lit(lit, e.pos)?));
            }
        }
        let arm_l: Vec<usize> = arms.iter().map(|_| self.em().new_label()).collect();
        let end = self.em().new_label();
        let else_l = if els.is_some() { self.em().new_label() } else { end };
        if pats.is_empty() {
            if !simple_pair(&ts) {
                self.gen(&ts);
                self.em().op(op::DROP);
                self.em().op(op::DROP);
            }
        } else {
            self.note_use(self.funcs.len());
            let (r, n, temps) = self.spill_pair(&ts);
            let x = TE::Pair(Box::new(r), Box::new(n));
            for (k, p) in pats {
                let c = TE::StrEq(Box::new(x.clone()), Box::new(p), false);
                self.gen_cond(&c, arm_l[k], true);
            }
            for t in temps.into_iter().rev() {
                self.free_temp(t);
            }
            self.jump(op::JMP, else_l);
        }
        let n = arms.len();
        for (k, arm) in arms.iter().enumerate() {
            self.place_label(arm_l[k]);
            self.block(&arm.body)?;
            if k + 1 < n || els.is_some() {
                self.jump(op::JMP, end);
            }
        }
        if let Some(b) = els {
            self.place_label(else_l);
            self.block(b)?;
        }
        self.place_label(end);
        Ok(())
    }

    /// ループの本体。break は end へ、continue は cont へ（end・cont は呼び出し側が置く）
    fn loop_body(&mut self, body: &Block, end: usize, cont: usize) -> Res<()> {
        let fx = self.fx.as_mut().unwrap();
        let label = fx.next_label.take();
        fx.loops.push((end, cont, label));
        self.block(body)?;
        self.fx.as_mut().unwrap().loops.pop();
        Ok(())
    }

    fn assign(&mut self, target: &Expr, aop: Option<BinOp>, value: &Expr, pos: Pos) -> Res<()> {
        let lv = self.lvalue(target)?;
        let ty = match &lv {
            LV::Local(_, t) | LV::Global(_, t) | LV::Mem(_, t) => t.clone(),
        };
        if ty.is_aggregate() {
            // 構造体・配列の丸ごとの代入は MCOPY
            if aop.is_some() {
                return err(pos, format!("compound assignment cannot be applied to type {}", self.tn(&ty)));
            }
            let LV::Mem(dst, _) = lv else { unreachable!() };
            return self.store_agg(&dst, &ty, value, false);
        }
        let (rhs, rt) = self.check(value, Some(&ty))?;
        if !ty.is_scalar() && aop.is_some() {
            return err(pos, format!("compound assignment cannot be applied to type {}", self.tn(&ty)));
        }
        let rhs = match aop {
            None => self.conv(&ty, rhs, &rt, value.pos)?,
            Some(o) => {
                // 左辺の読み出しは後で差し替える（Local / Global / DupLoad）
                let lhs = match &lv {
                    LV::Local(s, _) => TE::Local(*s),
                    LV::Global(g, _) => TE::Global(*g),
                    LV::Mem(..) => TE::DupLoad(0, ty.clone()),
                };
                let (te, _) = self.binary(o, pos, (lhs, ty.clone()), (rhs, rt))?;
                te
            }
        };
        // 参照・スライスの由来（DESIGN.md §4.9）
        if matches!(ty, Ty::Ref(..) | Ty::Slice(..)) {
            match &lv {
                LV::Local(s, _) => {
                    let o = self.te_origin(&rhs);
                    if let Some(p) = self.slot_pos(*s) {
                        self.note_origin(p, o);
                    }
                }
                LV::Global(..) | LV::Mem(..) => self.check_static(&rhs, expr_start(value))?,
            }
        }
        match lv {
            LV::Local(s, t) => {
                // x += c / x -= c（i32・u32 で c が i8 に収まる）は INCL
                if let TE::Bin(o @ (BinOp::Add | BinOp::Sub), a, b, _) = &rhs {
                    if let (TE::Local(ls), TE::Const(c), true) = (&**a, &**b, matches!(t, Ty::I32 | Ty::U32)) {
                        let d = if *o == BinOp::Add { *c as i32 } else { (*c as i32).wrapping_neg() };
                        if *ls == s && (-128..=127).contains(&d) {
                            self.em().incl(s, d as i8);
                            self.wrote_local(s);
                            return Ok(());
                        }
                    }
                }
                self.gen(&rhs);
                if t.cells() == 2 {
                    self.em().imm(op::STL, (s + 1) as i64);
                    self.wrote_local(s + 1);
                }
                self.em().imm(op::STL, s as i64);
                self.wrote_local(s);
            }
            LV::Global(g, t) => {
                self.gen(&rhs);
                let GLoc::Cell(c) = self.globals[g].loc else { unreachable!() };
                if t.cells() == 2 {
                    self.em().imm(op::STG, (c + 1) as i64);
                }
                self.em().imm(op::STG, c as i64);
            }
            LV::Mem(p, t @ Ty::Slice(..)) => {
                // スライスのフィールド・要素：ref と要素数を 2 つの u32 として書く（DESIGN.md §4.8）
                match rhs {
                    TE::Pair(r, n) => {
                        let mut off = self.gen_addr(&p);
                        if off > 251 {
                            self.add_const(off);
                            off = 0;
                        }
                        self.em().op(op::DUP);
                        self.gen(&r);
                        self.em().imm(op::ST32, off as i64);
                        self.gen(&n);
                        self.em().imm(op::ST32, off as i64 + 4);
                    }
                    rhs => {
                        let _ = t;
                        self.gen(&rhs);
                        let (n, tn) = self.spill_top();
                        let (r, tr) = self.spill_top();
                        let mut off = self.gen_addr(&p);
                        if off > 251 {
                            self.add_const(off);
                            off = 0;
                        }
                        self.em().op(op::DUP);
                        self.gen(&r);
                        self.em().imm(op::ST32, off as i64);
                        self.gen(&n);
                        self.em().imm(op::ST32, off as i64 + 4);
                        self.free_temp(tr);
                        self.free_temp(tn);
                    }
                }
            }
            LV::Mem(p, t) => {
                let off = self.gen_addr(&p);
                let rhs = match rhs {
                    TE::Bin(o, a, b, bt) if matches!(*a, TE::DupLoad(..)) => {
                        TE::Bin(o, Box::new(TE::DupLoad(off, t.clone())), b, bt)
                    }
                    r => r,
                };
                self.gen(&rhs);
                self.em().imm(t.store_op(), off as i64);
            }
        }
        Ok(())
    }

    // ---- コード生成 ----

    /// 定数を足す（ADDI8 か PUSH; ADD）
    fn add_const(&mut self, v: u32) {
        if v == 0 {
            return;
        }
        if v <= 127 {
            self.em().imm(op::ADDI8, v as i64);
        } else {
            self.em().push_const(v);
            self.em().op(op::ADD);
        }
    }

    /// 位置の ref を積み、LD*/ST* の u8 オフセットに入れる残りを返す
    fn gen_addr(&mut self, p: &Place) -> u32 {
        // stat：まだ ref を積んでいない間の静的なアドレス。実行時の ref が基点なら先に積む
        let frame = matches!(p.base, Base::Frame(_));
        let (mut stat, mut have_ref) = match &p.base {
            Base::Static(b) | Base::Frame(b) => (*b, false),
            Base::Dyn(te) => {
                let te = (**te).clone();
                self.gen(&te);
                (0, true)
            }
        };
        let mut off = 0u32;
        for s in &p.steps {
            match s {
                Step::Off(o) if have_ref => off += o,
                Step::Off(o) => stat += o,
                Step::Index(i, len, size) => {
                    if !have_ref {
                        have_ref = true;
                        // ローカルを添字にした最初の要素の番地は、隠れローカルに残して使い回す（DESIGN.md §4.6）
                        if let (TE::Local(ix), true) = (i, self.em().reachable) {
                            if let Some(slot) = self.cache_find(stat, frame, *ix, *len, *size) {
                                self.em().ldl(slot);
                                continue;
                            }
                            self.push_base(stat, frame);
                            self.em().ldl(*ix);
                            if !self.index_in_range(i, &TE::Const(*len)) {
                                self.bchk(*len);
                            }
                            self.idx(*size);
                            self.cache_add(stat, frame, *ix, *len, *size);
                            continue;
                        }
                        self.push_base(stat, frame);
                    } else {
                        self.add_const(off);
                        off = 0;
                    }
                    self.gen(i);
                    if !self.index_in_range(i, &TE::Const(*len)) {
                        self.bchk(*len);
                    }
                    self.idx(*size);
                }
                Step::IndexV(i, n, size) => {
                    if !have_ref {
                        have_ref = true;
                        self.push_base(stat, frame);
                    } else {
                        self.add_const(off);
                        off = 0;
                    }
                    self.gen(i);
                    if !self.index_in_range(i, n) {
                        self.gen(n);
                        self.em().op(op::BCHKV);
                    }
                    self.idx(*size);
                }
            }
        }
        if !have_ref {
            self.push_base(stat, frame);
            return 0;
        }
        if off > 255 {
            self.add_const(off);
            return 0;
        }
        off
    }

    /// 静的なアドレスの ref を積む（bit31 が立っていれば ROM）。frame ならフレーム領域の中の位置（LADDR）。
    /// 64KB より先は PUSH_I32（DESIGN.md §4.9）
    fn push_base(&mut self, stat: u32, frame: bool) {
        if frame {
            self.em().imm(op::LADDR, stat as i64);
        } else if stat & 0x8000_0000 != 0 && stat & 0x7FFF_0000 == 0 {
            self.em().imm(op::PUSH_ROM, (stat & 0xFFFF) as i64);
        } else if stat & 0x8000_0000 != 0 {
            self.em().push_const(stat);
        } else if stat <= 0xFFFF {
            self.em().imm(op::GADDR, stat as i64);
        } else {
            self.em().push_const(stat);
        }
    }

    /// ( dst src -- ) size バイトをコピーする（MCOPY size。u16 に入らなければ 65532 バイトずつ。DESIGN.md §4.9）
    fn mcopy(&mut self, size: u32) {
        if size <= 0xFFFF {
            self.em().imm(op::MCOPY, size as i64);
            return;
        }
        let (src, ts) = self.spill_top();
        let (dst, td) = self.spill_top();
        let mut k = 0u32;
        while k < size {
            let n = (size - k).min(0xFFFC);
            self.gen(&dst);
            self.add_const(k);
            self.gen(&src);
            self.add_const(k);
            self.em().imm(op::MCOPY, n as i64);
            k += n;
        }
        self.free_temp(td);
        self.free_temp(ts);
    }

    /// 添字の検査（BCHK len。u16 に入らなければ PUSH_I32 len; BCHKV。DESIGN.md §4.9）
    fn bchk(&mut self, len: u32) {
        if len <= 0xFFFF {
            self.em().imm(op::BCHK, len as i64);
        } else {
            self.em().push_const(len);
            self.em().op(op::BCHKV);
        }
    }

    /// ref + 添字 × size（IDX size。u16 に入らなければ PUSH_I32 size; MUL; ADD）
    fn idx(&mut self, size: u32) {
        if size <= 0xFFFF {
            self.em().imm(op::IDX, size as i64);
        } else {
            self.em().push_const(size);
            self.em().op(op::MUL);
            self.em().op(op::ADD);
        }
    }

    fn gen_addr_full(&mut self, p: &Place) {
        let off = self.gen_addr(p);
        self.add_const(off);
    }

    fn ext(&mut self, t: &Ty) {
        if let Some(o) = t.ext_op() {
            self.em().op(o);
        }
    }

    fn gen(&mut self, te: &TE) {
        match te {
            TE::Const(v) => self.em().push_const(*v),
            TE::Rom(o) => self.em().imm(op::PUSH_ROM, *o as i64),
            TE::Local(s) => self.em().ldl(*s),
            TE::Global(g) => {
                let GLoc::Cell(c) = self.globals[*g].loc else { unreachable!() };
                self.em().imm(op::LDG, c as i64);
            }
            TE::Load(p, t) => {
                let off = self.gen_addr(p);
                self.em().imm(t.load_op(), off as i64);
            }
            TE::DupLoad(off, t) => {
                self.em().op(op::DUP);
                self.em().imm(t.load_op(), *off as i64);
            }
            TE::Neg(x, t) => {
                self.gen(x);
                if *t == Ty::F32 {
                    self.em().op(op::FNEG);
                } else {
                    self.em().op(op::NEG);
                    self.ext(t);
                }
            }
            TE::BitNot(x, t) => {
                self.gen(x);
                self.em().op(op::BNOT);
                if !t.is_signed() {
                    self.ext(t); // 符号付きは符号拡張済みのまま
                }
            }
            TE::Not(x) => {
                self.gen(x);
                self.em().op(op::EQZ);
            }
            TE::AndAnd(a, b) | TE::OrOr(a, b) => {
                let end = self.em().new_label();
                self.gen(a);
                self.em().op(op::DUP);
                self.jump(if matches!(te, TE::AndAnd(..)) { op::JZ } else { op::JNZ }, end);
                self.em().op(op::DROP);
                self.gen(b);
                self.place_label(end);
            }
            TE::Bin(o, a, b, t) => self.gen_bin(*o, a, b, t),
            TE::Cast(x, from, to) => {
                self.gen(x);
                self.gen_cast(from, to);
            }
            TE::Call(f, args) => {
                for a in args {
                    self.gen(a);
                }
                self.em().imm(op::CALL, *f as i64);
            }
            TE::CallI(f, args, n, ret) => {
                for a in args {
                    self.gen(a);
                }
                self.gen(f);
                self.em().u8u8(op::CALLI, *n, *ret);
            }
            TE::CallN(id, args, ret) => {
                for a in args {
                    self.gen(a);
                }
                self.em().imm(op::CALLN, *id as i64);
                // ネイティブの戻り値も狭い整数型の不変条件に合わせる
                if let Some(t) = ret {
                    self.ext(t);
                }
            }
            TE::MinMax(is_max, a, b, t) => {
                // min：a > b なら b、max：a < b なら b。f32 は a が NaN でも b（NaN でない方を返す）
                let (a, ta) = self.spill(a);
                let (b, tb) = self.spill(b);
                let take_b = self.em().new_label();
                let end = self.em().new_label();
                let c = if *t == Ty::F32 {
                    let o = if *is_max { BinOp::Gt } else { BinOp::Lt };
                    TE::OrOr(
                        Box::new(TE::Bin(o, Box::new(b.clone()), Box::new(a.clone()), Ty::F32)),
                        Box::new(TE::Bin(BinOp::Ne, Box::new(a.clone()), Box::new(a.clone()), Ty::F32)),
                    )
                } else {
                    let o = if *is_max { BinOp::Lt } else { BinOp::Gt };
                    TE::Bin(o, Box::new(a.clone()), Box::new(b.clone()), t.clone())
                };
                self.gen_cond(&c, take_b, true);
                self.gen(&a);
                self.jump(op::JMP, end);
                self.place_label(take_b);
                self.gen(&b);
                self.place_label(end);
                self.free_temp(tb);
                self.free_temp(ta);
            }
            TE::Abs(x, t) => {
                if *t == Ty::F32 {
                    // 符号ビットを落とす（-0.0 も NaN もそのまま正しい）
                    self.gen(x);
                    self.em().push_const(0x7FFF_FFFF);
                    self.em().op(op::AND);
                    return;
                }
                let (x, tx) = self.spill(x);
                let pos = self.em().new_label();
                let end = self.em().new_label();
                self.gen_cond(&TE::Bin(BinOp::Ge, Box::new(x.clone()), Box::new(TE::Const(0)), t.clone()), pos, true);
                self.gen(&x);
                self.em().op(op::NEG);
                self.ext(t);
                self.jump(op::JMP, end);
                self.place_label(pos);
                self.gen(&x);
                self.place_label(end);
                self.free_temp(tx);
            }
            TE::Assert(c) => {
                let ok = self.em().new_label();
                self.gen_cond(c, ok, true);
                self.em().imm(op::TRAP, 0);
                self.place_label(ok);
            }
            TE::Trap(n) => self.em().imm(op::TRAP, *n as i64),
            TE::Addr(p) => self.gen_addr_full(p),
            TE::Pair(a, b) => {
                self.gen(a);
                self.gen(b);
            }
            TE::GCell(c) => self.em().imm(op::LDG, *c as i64),
            TE::LoadPair(p) => {
                // ref; DUP; LD32 off; SWAP; LD32 off+4
                let mut off = self.gen_addr(p);
                if off > 251 {
                    self.add_const(off);
                    off = 0;
                }
                self.em().op(op::DUP);
                self.em().imm(op::LD32, off as i64);
                self.em().op(op::SWAP);
                self.em().imm(op::LD32, off as i64 + 4);
            }
            TE::Snd(x) => {
                self.gen(x);
                self.em().op(op::SWAP);
                self.em().op(op::DROP);
            }
            TE::IdxP(x, i, size) => {
                // ( ref n ) i SWAP BCHKV IDX
                self.gen(x);
                self.gen(i);
                self.em().op(op::SWAP);
                self.em().op(op::BCHKV);
                self.idx(*size);
            }
            TE::Range(x, a, b, size) => self.gen_range(x, a.as_deref(), b.as_deref(), *size),
            TE::StrEq(a, b, ne) => {
                self.gen(a);
                self.gen(b);
                let f = self.str_eq.expect("__str_eq has a number");
                self.em().imm(op::CALL, f as i64);
                if *ne {
                    self.em().op(op::EQZ);
                }
            }
            TE::Seq(v) => {
                for x in v {
                    self.gen(x);
                }
            }
            TE::ResTag(r, ok) => {
                let (tag, _val, temps) = self.spill_pair(r);
                self.gen(&tag);
                if *ok {
                    self.em().op(op::EQZ);
                }
                for t in temps.into_iter().rev() {
                    self.free_temp(t);
                }
            }
            TE::ResOr(r, d, want) => {
                let (tag, val, temps) = self.spill_pair(r);
                let c = TE::Bin(BinOp::Eq, Box::new(tag), Box::new(TE::Const(*want)), Ty::U32);
                self.gen(&TE::Select(Box::new(c), Box::new(val), d.clone()));
                for t in temps.into_iter().rev() {
                    self.free_temp(t);
                }
            }
            TE::Select(c, a, b) => {
                let yes = self.em().new_label();
                let end = self.em().new_label();
                self.gen_cond(c, yes, true);
                self.gen(b);
                self.jump(op::JMP, end);
                self.place_label(yes);
                self.gen(a);
                self.place_label(end);
            }
            TE::FrameLit(off, ents, init) => {
                self.store_ents(&Place::frame(*off), ents, *init);
                self.push_base(*off, true);
            }
            TE::Format(buf, calls) => {
                // バッファを 2 回読める形にし、位置を一時ローカルに置く。呼び出しごとに位置を書き直す
                let (r, n, temps) = self.spill_pair(buf);
                self.em().op(op::PUSH_0);
                let (p, tp) = self.spill_top();
                let saved = self.fmt_ctx.replace((r.clone(), n, p.clone()));
                for c in calls {
                    self.gen(c);
                    let TE::Local(slot) = p else { unreachable!() };
                    self.em().imm(op::STL, slot as i64);
                    self.wrote_local(slot);
                }
                self.fmt_ctx = saved;
                self.gen(&r);
                self.gen(&p);
                self.free_temp(tp);
                for t in temps.into_iter().rev() {
                    self.free_temp(t);
                }
            }
            TE::FmtBuf => {
                let (r, n, _) = self.fmt_ctx.clone().expect("FmtBuf outside of format");
                self.gen(&r);
                self.gen(&n);
            }
            TE::FmtPos => {
                let (_, _, p) = self.fmt_ctx.clone().expect("FmtPos outside of format");
                self.gen(&p);
            }
        }
    }

    /// 2 セルの値を、2 回読める ref と要素数にする（必要なら一時ローカルに置く）
    fn spill_pair(&mut self, x: &TE) -> (TE, TE, Vec<Option<u8>>) {
        match x {
            TE::Pair(r, n) => {
                let (r, tr) = if simple(r) { ((**r).clone(), None) } else { self.spill(r) };
                let (n, tn) = if simple(n) { ((**n).clone(), None) } else { self.spill(n) };
                (r, n, vec![tr, tn])
            }
            x => {
                self.gen(x);
                let (n, tn) = self.spill_top();
                let (r, tr) = self.spill_top();
                // spill_top は後から取った番号が大きいので、tn を先に返す（解放は逆順）
                (r, n, vec![tn, tr])
            }
        }
    }

    /// x[a..b]（DESIGN.md §4.8）：b <= n、a <= b を BCHKV で調べ（符号なし）、ref + a*size と b - a を積む
    fn gen_range(&mut self, x: &TE, a: Option<&TE>, b: Option<&TE>, size: u32) {
        let (r, n, mut temps) = self.spill_pair(x);
        let (a, ta) = match a {
            Some(a) if !matches!(a, TE::Const(0)) => {
                let (t, s) = if simple(a) { (a.clone(), None) } else { self.spill(a) };
                (Some(t), s)
            }
            _ => (None, None),
        };
        temps.push(ta);
        let (b, tb) = match b {
            Some(b) => {
                let (t, s) = if simple(b) { (b.clone(), None) } else { self.spill(b) };
                (Some(t), s)
            }
            None => (None, None),
        };
        temps.push(tb);
        // i <= lim を調べる（i が lim + 1 より小さい）。定数どうしで成り立つなら何もしない
        let check = |this: &mut Self, i: &TE, lim: &TE| {
            if let (TE::Const(i), TE::Const(l)) = (i, lim) {
                if i <= l {
                    return;
                }
            }
            this.gen(i);
            match lim {
                TE::Const(l) => this.em().push_const(l.wrapping_add(1)),
                l => {
                    this.gen(l);
                    this.em().imm(op::ADDI8, 1);
                }
            }
            this.em().op(op::BCHKV);
            this.em().op(op::DROP);
        };
        if let Some(b) = &b {
            check(self, b, &n);
        }
        let hi = b.clone().unwrap_or_else(|| n.clone());
        if let Some(a) = &a {
            check(self, a, &hi);
        }
        // ref + a*size
        self.gen(&r);
        match &a {
            None => {}
            Some(TE::Const(c)) => self.add_const(c.wrapping_mul(size)),
            Some(a) => {
                self.gen(a);
                self.idx(size);
            }
        }
        // b - a
        match &a {
            None => self.gen(&hi),
            Some(a) => self.gen_bin(BinOp::Sub, &hi, a, &Ty::U32),
        }
        for t in temps.into_iter().rev() {
            self.free_temp(t);
        }
    }

    /// 2 回読む値を用意する。定数・ローカルはそのまま、それ以外は計算して一時ローカルに置く
    fn spill(&mut self, te: &TE) -> (TE, Option<u8>) {
        if matches!(te, TE::Const(_) | TE::Local(_)) {
            return (te.clone(), None);
        }
        let fx = self.fx.as_mut().unwrap();
        let slot = if fx.next >= 255 {
            fx.temp_overflow = true;
            254
        } else {
            let s = fx.next as u8;
            fx.next += 1;
            fx.max = fx.max.max(fx.next);
            s
        };
        fx.dirty[slot as usize] = true;
        self.gen(te);
        self.em().imm(op::STL, slot as i64);
        self.wrote_local(slot);
        (TE::Local(slot), Some(slot))
    }

    /// スタックの一番上の値を一時ローカルに置く
    fn spill_top(&mut self) -> (TE, Option<u8>) {
        let fx = self.fx.as_mut().unwrap();
        let slot = if fx.next >= 255 {
            fx.temp_overflow = true;
            254
        } else {
            let s = fx.next as u8;
            fx.next += 1;
            fx.max = fx.max.max(fx.next);
            s
        };
        fx.dirty[slot as usize] = true;
        self.em().imm(op::STL, slot as i64);
        self.wrote_local(slot);
        (TE::Local(slot), Some(slot))
    }

    fn free_temp(&mut self, t: Option<u8>) {
        let (Some(slot), fx) = (t, self.fx.as_mut().unwrap()) else { return };
        if fx.temp_overflow {
            return;
        }
        fx.next = slot as u32;
        let next = fx.next;
        fx.cache.retain(|e| (e.slot as u32) < next && (e.idx as u32) < next);
    }

    fn gen_bin(&mut self, o: BinOp, a: &TE, b: &TE, t: &Ty) {
        if *t == Ty::F32 {
            self.gen(a);
            self.gen(b);
            let seq: &[u8] = match o {
                BinOp::Add => &[op::FADD],
                BinOp::Sub => &[op::FSUB],
                BinOp::Mul => &[op::FMUL],
                BinOp::Div => &[op::FDIV],
                BinOp::Eq => &[op::FEQ],
                BinOp::Ne => &[op::FEQ, op::EQZ],
                BinOp::Lt => &[op::FLT],
                BinOp::Le => &[op::FLE],
                BinOp::Gt => &[op::SWAP, op::FLT],
                BinOp::Ge => &[op::SWAP, op::FLE],
                _ => unreachable!(),
            };
            for &x in seq {
                self.em().op(x);
            }
            return;
        }
        // c + x などの入れ替えられる演算は、定数を右にする（定数の評価は見えないので、評価順は変わらない）
        if matches!(a, TE::Const(_))
            && !matches!(b, TE::Const(_))
            && matches!(o, BinOp::Add | BinOp::Mul | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Eq | BinOp::Ne)
        {
            return self.gen_bin(o, b, a, t);
        }
        // x + c / x - c（c が i8 に収まる）は ADDI8、x == 0 は EQZ
        if let TE::Const(c) = b {
            let d = match o {
                BinOp::Add => Some(*c as i32),
                BinOp::Sub => Some((*c as i32).wrapping_neg()),
                _ => None,
            };
            if let Some(d) = d.filter(|d| (-128..=127).contains(d)) {
                self.gen(a);
                self.em().imm(op::ADDI8, d as i64);
                self.ext(t);
                return;
            }
            if o == BinOp::Eq && *c == 0 {
                self.gen(a);
                self.em().op(op::EQZ);
                return;
            }
        }
        self.gen(a);
        self.gen(b);
        let s = t.is_signed();
        let code = match o {
            BinOp::Add => op::ADD,
            BinOp::Sub => op::SUB,
            BinOp::Mul => op::MUL,
            BinOp::Div if s => op::DIV_S,
            BinOp::Div => op::DIV_U,
            BinOp::Rem if s => op::REM_S,
            BinOp::Rem => op::REM_U,
            BinOp::And => op::AND,
            BinOp::Or => op::OR,
            BinOp::Xor => op::XOR,
            BinOp::Shl => op::SHL,
            BinOp::Shr if s => op::SHR_S,
            BinOp::Shr => op::SHR_U,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => cmp_op(o, s),
            BinOp::AndAnd | BinOp::OrOr => unreachable!(),
        };
        self.em().op(code);
        // 狭い型の幅でラップさせる（AND/OR/XOR/右シフト/剰余は拡張済みの形を保つ）
        let wraps = match o {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Shl => true,
            BinOp::Div => s, // i8: -128 / -1
            _ => false,
        };
        if wraps {
            self.ext(t);
        }
    }

    fn gen_cast(&mut self, from: &Ty, to: &Ty) {
        match (from, to) {
            (Ty::F32, Ty::F32) => {}
            (Ty::F32, _) => {
                // F2I で i32 に飽和変換し、狭い型へは切り詰める
                self.em().op(op::F2I);
                self.ext(to);
            }
            (Ty::U32, Ty::F32) => {
                // 2^31 以上は I2F に負数として渡ってしまうので、半分にして（最下位ビットは丸めのために残す）2倍する
                let small = self.em().new_label();
                let end = self.em().new_label();
                let em = self.em();
                em.op(op::DUP);
                em.op(op::PUSH_0);
                em.op(op::LT_S);
                em.jump(op::JZ, small);
                em.op(op::DUP);
                em.op(op::PUSH_1);
                em.op(op::SHR_U);
                em.op(op::SWAP);
                em.op(op::PUSH_1);
                em.op(op::AND);
                em.op(op::OR);
                em.op(op::I2F);
                em.op(op::DUP);
                em.op(op::FADD);
                em.jump(op::JMP, end);
                em.place(small);
                em.op(op::I2F);
                em.place(end);
            }
            (_, Ty::F32) => self.em().op(op::I2F),
            _ => {
                if !int_subset(from, to) {
                    self.ext(to);
                }
            }
        }
    }
}

impl FnCtx {
    fn new(name: &str, ret: Option<Ty>) -> FnCtx {
        FnCtx {
            name: name.to_string(),
            scopes: vec![Vec::new()],
            next: 0,
            max: 0,
            ret,
            task: false,
            loops: Vec::new(),
            next_label: None,
            em: Emitter::default(),
            dirty: [false; 256],
            cache: Vec::new(),
            label_cache: HashMap::new(),
            sites: 0,
            site_hit: Vec::new(),
            site_on: None,
            temp_overflow: false,
            frame_size: 0,
            origins: HashMap::new(),
            origin_grew: false,
            loop_bounds: Vec::new(),
            had_err: false,
            bad_locals: HashSet::new(),
        }
    }
}

/// 文の並びの中に、名前 name の変数そのものへの代入（`name = ...`・`name += ...`）があるか
fn assigns(stmts: &[Stmt], name: &str) -> bool {
    fn blk(b: &Block, name: &str) -> bool {
        assigns(&b.stmts, name)
    }
    stmts.iter().any(|st| match &st.kind {
        StmtKind::Assign { target, .. } => {
            let mut t = target;
            while let ExprKind::Paren(x) = &t.kind {
                t = x;
            }
            matches!(&t.kind, ExprKind::Ident(n) if n == name)
        }
        StmtKind::If { then, els, .. } => {
            blk(then, name) || els.as_deref().is_some_and(|e| assigns(std::slice::from_ref(e), name))
        }
        StmtKind::While { body, .. } | StmtKind::For { body, .. } | StmtKind::Loop(body) | StmtKind::Block(body) => {
            blk(body, name)
        }
        StmtKind::Match { arms, els, .. } => {
            arms.iter().any(|a| blk(&a.body, name)) || els.as_ref().is_some_and(|b| blk(b, name))
        }
        StmtKind::Labeled(_, _, inner) => assigns(std::slice::from_ref(inner), name),
        _ => false,
    })
}

/// 整数の比較演算子の命令（s：符号付き）
/// 式の値のセル数（スライスの値は 2）
/// 式の書き始めの位置（二項演算・添字・フィールドの式の pos は演算子の位置なので、左端までたどる）
fn expr_start(e: &Expr) -> Pos {
    match &e.kind {
        ExprKind::Binary(_, a, _)
        | ExprKind::Index(a, _)
        | ExprKind::Range(a, ..)
        | ExprKind::Field(a, _)
        | ExprKind::Cast(a, _) => expr_start(a),
        ExprKind::CallV(f, _) => expr_start(f),
        _ => e.pos,
    }
}

/// スライスの値（2 セル）の要素数
fn slice_len(te: TE) -> TE {
    match te {
        TE::Pair(r, n) if simple(&r) => *n,
        TE::LoadPair(p) => {
            let mut p = *p;
            p.steps.push(Step::Off(4));
            TE::Load(Box::new(p), Ty::U32)
        }
        te => TE::Snd(Box::new(te)),
    }
}

fn cmp_op(o: BinOp, s: bool) -> u8 {
    match o {
        BinOp::Eq => op::EQ,
        BinOp::Ne => op::NE,
        BinOp::Lt if s => op::LT_S,
        BinOp::Lt => op::LT_U,
        BinOp::Le if s => op::LE_S,
        BinOp::Le => op::LE_U,
        BinOp::Gt if s => op::GT_S,
        BinOp::Gt => op::GT_U,
        BinOp::Ge if s => op::GE_S,
        BinOp::Ge => op::GE_U,
        _ => unreachable!("not a comparison"),
    }
}

/// 式の中で使う名前（変数・関数・型・構造体リテラルの名前）を集める。エラーを重ねて出さないために使う
fn expr_names<'e>(e: &'e Expr, out: &mut Vec<&'e str>) {
    match &e.kind {
        ExprKind::Ident(n) => out.push(n),
        ExprKind::Call(n, args) => {
            out.push(n);
            args.iter().for_each(|a| expr_names(a, out));
        }
        ExprKind::CallV(f, args) => {
            expr_names(f, out);
            args.iter().for_each(|a| expr_names(a, out));
        }
        ExprKind::StructLit(n, fs) => {
            out.push(n);
            fs.iter().for_each(|(_, _, x)| expr_names(x, out));
        }
        ExprKind::Cast(x, t) => {
            expr_names(x, out);
            type_names(t, out);
        }
        ExprKind::Unary(_, x)
        | ExprKind::Field(x, _)
        | ExprKind::Paren(x)
        | ExprKind::Ref(x, _)
        | ExprKind::Deref(x)
        | ExprKind::Try(x) => expr_names(x, out),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::ArrayRep(a, b) => {
            expr_names(a, out);
            expr_names(b, out);
        }
        ExprKind::Range(x, a, b) => {
            expr_names(x, out);
            a.iter().chain(b).for_each(|y| expr_names(y, out));
        }
        ExprKind::ArrayLit(xs) => xs.iter().for_each(|x| expr_names(x, out)),
        ExprKind::If(c, a, b) => {
            expr_names(c, out);
            expr_names(a, out);
            expr_names(b, out);
        }
        ExprKind::FStr(ps) => ps.iter().for_each(|p| {
            if let FPartE::Expr(x, _) = p {
                expr_names(x, out)
            }
        }),
        #[allow(unreachable_patterns)]
        _ => {}
    }
}

/// 型の中で使う名前（構造体・enum・配列の長さの定数）を集める
fn type_names<'e>(t: &'e TypeExpr, out: &mut Vec<&'e str>) {
    match t {
        TypeExpr::Named(n, _) => out.push(n),
        TypeExpr::Array(el, n, _) => {
            type_names(el, out);
            expr_names(n, out);
        }
        TypeExpr::Ref(x, ..) | TypeExpr::Slice(x, ..) => type_names(x, out),
        TypeExpr::Generic(n, xs, _) => {
            out.push(n);
            xs.iter().for_each(|x| type_names(x, out))
        }
        TypeExpr::Const(e) => expr_names(e, out),
        TypeExpr::Fn(ps, r, _) => {
            ps.iter().for_each(|p| type_names(p, out));
            r.iter().for_each(|x| type_names(x, out));
        }
    }
}

/// 2 つの名前の編集距離（挿入・削除・置換・隣どうしの入れ替えを 1 とする）
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, x) in d[0].iter_mut().enumerate() {
        *x = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let c = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + c);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}
