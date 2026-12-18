/*
 * pps_bind.hpp — C++ の関数をネイティブ関数としてバインドする（C++17、ヘッダのみ、docs/DESIGN.md §6.1）
 *
 *   #include "pps_bind.hpp"
 *   static constexpr auto natives = pps::sorted({     // constexpr で name_hash の昇順に並べる
 *       PPS_BIND(gpio_write),                          // void gpio_write(uint8_t, bool)
 *       PPS_BIND(millis),                              // uint32_t millis()
 *       PPS_BIND_AS("led_set", Led::set),              // 静的メンバ関数、キャプチャなしラムダ（+lambda）も可
 *   });
 *   // cfg.natives = natives.data(); cfg.n_natives = natives.size(); cfg.natives_sorted = 1;
 *
 * サンク（pps_native_fn の形）は関数の型からテンプレートで作り、name_hash と sig は constexpr で計算する。
 * 表の name は NULL（名前の文字列を Flash に置かない）。標準ライブラリのヘッダは、あれば <string_view> だけを使う（フリースタンディング向け）。
 * 例外・RTTI は使わない（-fno-exceptions -fno-rtti で使える）。
 *
 * 型の対応：bool、8/16/32 ビットの整数（int・long などの別名も幅と符号で決まる）、float、
 * str（引数のみ）：pps::str（data()・size()）か、<string_view> があれば std::string_view。NUL 終端はない
 * （DESIGN.md §4.8。不正な ref ならサンクが PPS_E_MEM を返す）。戻り値は void、上の型（str を除く）、
 * または pps_status（戻り値なしのネイティブとして扱い、PPS_OK 以外でスクリプトを止める）。
 * スライス：&[T] は pps::slice<T>、&mut [T] は pps::slice_mut<T>（T は bool・int8_t〜uint32_t・float）。
 * 中身は整列していないリトルエンディアンなので、要素は s[i]・s.set(i, v) で読み書きする（uint8_t なら data() も使える）。
 * ref が範囲外ならサンクが PPS_E_MEM を返す。引数の上限 8 はセルで数える（スライスは 2）。
 */
#ifndef PPS_BIND_HPP
#define PPS_BIND_HPP

#if !defined(__cplusplus) || __cplusplus < 201703L
#error "pps_bind.hpp needs C++17"
#endif

#include "pps_bind.h"

#if defined(__has_include)
#if __has_include(<string_view>)
#include <string_view>
#define PPS_BIND_STRING_VIEW 1
#endif
#endif

namespace pps {

/* str の引数（ポインタと長さ。NUL 終端はない） */
class str {
public:
    constexpr str(const char *p, uint32_t n) : p_(p), n_(n) {}
    constexpr const char *data() const { return p_; }
    constexpr uint32_t size() const { return n_; }
    constexpr bool empty() const { return n_ == 0u; }
    /* i < size() であること（範囲は検査しない） */
    constexpr char operator[](uint32_t i) const { return p_[i]; }
    constexpr const char *begin() const { return p_; }
    constexpr const char *end() const { return p_ + n_; }

private:
    const char *p_;
    uint32_t n_;
};

namespace detail {

template <class A, class B> struct same { static constexpr bool value = false; };
template <class A> struct same<A, A> { static constexpr bool value = true; };

template <unsigned long... I> struct seq {};
template <unsigned long N, unsigned long... I> struct make_seq : make_seq<N - 1, N - 1, I...> {};
template <unsigned long... I> struct make_seq<0, I...> { using type = seq<I...>; };

constexpr uint32_t fnv1a(const char *s)
{
    uint32_t h = 2166136261u;
    for (; *s != '\0'; s++) {
        h ^= static_cast<uint8_t>(*s);
        h *= 16777619u;
    }
    return h;
}

/* pps_sig と同じ計算（codes[0] は戻り値） */
template <unsigned long N> constexpr uint16_t sig(const uint8_t (&codes)[N])
{
    uint32_t h = 2166136261u;
    for (unsigned long i = 0; i < N; i++) {
        h ^= codes[i];
        h *= 16777619u;
    }
    uint16_t s = static_cast<uint16_t>((h >> 16) ^ (h & 0xFFFFu));
    return s == 0u ? 1u : s;
}

/* 整数型：幅と符号で決める（int32_t が int でも long でも、int や long の関数をそのまま使える） */
template <class T, unsigned Size = sizeof(T), bool Signed = (static_cast<T>(-1) < static_cast<T>(0))> struct int_conv;
template <class T> struct int_conv<T, 1, true> {
    static constexpr uint8_t code = PPS_T_I8;
    static T arg(pps_vm *, const uint32_t *a) { return static_cast<T>(pps_arg_i8(a[0])); }
    static uint32_t ret(T x) { return pps_ret_i8(static_cast<int8_t>(x)); }
};
template <class T> struct int_conv<T, 1, false> {
    static constexpr uint8_t code = PPS_T_U8;
    static T arg(pps_vm *, const uint32_t *a) { return static_cast<T>(pps_arg_u8(a[0])); }
    static uint32_t ret(T x) { return pps_ret_u8(static_cast<uint8_t>(x)); }
};
template <class T> struct int_conv<T, 2, true> {
    static constexpr uint8_t code = PPS_T_I16;
    static T arg(pps_vm *, const uint32_t *a) { return static_cast<T>(pps_arg_i16(a[0])); }
    static uint32_t ret(T x) { return pps_ret_i16(static_cast<int16_t>(x)); }
};
template <class T> struct int_conv<T, 2, false> {
    static constexpr uint8_t code = PPS_T_U16;
    static T arg(pps_vm *, const uint32_t *a) { return static_cast<T>(pps_arg_u16(a[0])); }
    static uint32_t ret(T x) { return pps_ret_u16(static_cast<uint16_t>(x)); }
};
template <class T> struct int_conv<T, 4, true> {
    static constexpr uint8_t code = PPS_T_I32;
    static T arg(pps_vm *, const uint32_t *a) { return static_cast<T>(pps_arg_i32(a[0])); }
    static uint32_t ret(T x) { return pps_ret_i32(static_cast<int32_t>(x)); }
};
template <class T> struct int_conv<T, 4, false> {
    static constexpr uint8_t code = PPS_T_U32;
    static T arg(pps_vm *, const uint32_t *a) { return static_cast<T>(pps_arg_u32(a[0])); }
    static uint32_t ret(T x) { return pps_ret_u32(static_cast<uint32_t>(x)); }
};

/* 型ごとの変換。整数型は幅と符号で決まり、それ以外で下に無い型（64 ビット整数、double、ポインタなど）は
 * 使ったところでコンパイルエラーになる。plain char は符号が処理系で違うので使えない（int8_t / uint8_t を使う） */
template <class T> struct conv : int_conv<T> {};
template <> struct conv<char>;
template <> struct conv<bool> {
    static constexpr uint8_t code = PPS_T_BOOL;
    static bool arg(pps_vm *, const uint32_t *a) { return pps_arg_bool(a[0]); }
    static uint32_t ret(bool b) { return pps_ret_bool(b); }
};
template <> struct conv<float> {
    static constexpr uint8_t code = PPS_T_F32;
    static float arg(pps_vm *, const uint32_t *a) { return pps_arg_f32(a[0]); }
    static uint32_t ret(float f) { return pps_ret_f32(f); }
};
/* str は &[u8] と同じ型コード、ref と長さの 2 セル。呼び出しの前に check で確かめてあるので NULL にはならない */
template <> struct conv<str> {
    static constexpr uint8_t code = static_cast<uint8_t>(PPS_T_SLICE + PPS_T_U8);
    static str arg(pps_vm *vm, const uint32_t *a) { return str(pps_arg_str(vm, a[0], a[1]), a[1]); }
};
#ifdef PPS_BIND_STRING_VIEW
template <> struct conv<std::string_view> {
    static constexpr uint8_t code = static_cast<uint8_t>(PPS_T_SLICE + PPS_T_U8);
    static std::string_view arg(pps_vm *vm, const uint32_t *a)
    {
        return std::string_view(pps_arg_str(vm, a[0], a[1]), a[1]);
    }
};
#endif
/* 値渡しの const（f(const int x)）は関数の型に現れないので扱わなくてよい */

/* スライスの要素の読み書き（リトルエンディアン、整列していない） */
template <class T> struct elem;
#define PPS_ELEM_(T, S, C, G, P)                                                         \
    template <> struct elem<T> {                                                         \
        static constexpr uint32_t size = S;                                              \
        static constexpr uint8_t code = C;                                               \
        static T get(const uint8_t *p, uint32_t i) { return static_cast<T>(G(p, i)); }  \
        static void set(uint8_t *p, uint32_t i, T v) { P(p, i, v); }                     \
    };
PPS_ELEM_(bool, 1u, PPS_T_BOOL, pps_get_bool, pps_set_bool)
PPS_ELEM_(int8_t, 1u, PPS_T_I8, pps_get_i8, pps_set_i8)
PPS_ELEM_(uint8_t, 1u, PPS_T_U8, pps_get_u8, pps_set_u8)
PPS_ELEM_(int16_t, 2u, PPS_T_I16, pps_get_i16, pps_set_i16)
PPS_ELEM_(uint16_t, 2u, PPS_T_U16, pps_get_u16, pps_set_u16)
PPS_ELEM_(int32_t, 4u, PPS_T_I32, pps_get_i32, pps_set_i32)
PPS_ELEM_(uint32_t, 4u, PPS_T_U32, pps_get_u32, pps_set_u32)
PPS_ELEM_(float, 4u, PPS_T_F32, pps_get_f32, pps_set_f32)
#undef PPS_ELEM_

} /* namespace detail */

/* &[T] の引数（span に近い読み出し専用の型。T は bool・int8_t〜uint32_t・float） */
template <class T> class slice {
public:
    slice(const uint8_t *p, uint32_t n) : p_(p), n_(n) {}
    uint32_t size() const { return n_; }
    bool empty() const { return n_ == 0u; }
    /* 先頭のバイト（uint8_t の要素ならそのまま配列として使える） */
    const uint8_t *data() const { return p_; }
    /* i < size() であること（範囲は検査しない） */
    T operator[](uint32_t i) const { return detail::elem<T>::get(p_, i); }

    class iterator {
    public:
        iterator(const uint8_t *p, uint32_t i) : p_(p), i_(i) {}
        T operator*() const { return detail::elem<T>::get(p_, i_); }
        iterator &operator++() { i_++; return *this; }
        bool operator!=(const iterator &o) const { return i_ != o.i_; }
    private:
        const uint8_t *p_;
        uint32_t i_;
    };
    iterator begin() const { return iterator(p_, 0u); }
    iterator end() const { return iterator(p_, n_); }

private:
    const uint8_t *p_;
    uint32_t n_;
};

/* &mut [T] の引数 */
template <class T> class slice_mut : public slice<T> {
public:
    slice_mut(uint8_t *p, uint32_t n) : slice<T>(p, n), q_(p) {}
    uint8_t *data() const { return q_; }
    /* i < size() であること（範囲は検査しない） */
    void set(uint32_t i, T v) const { detail::elem<T>::set(q_, i, v); }

private:
    uint8_t *q_;
};

namespace detail {

template <class T> struct conv<slice<T>> {
    static constexpr uint8_t code = static_cast<uint8_t>(PPS_T_SLICE + elem<T>::code);
    /* 呼び出しの前に ok で確かめてある */
    static slice<T> arg(pps_vm *vm, const uint32_t *a) { return slice<T>(pps_arg_slice(vm, a[0], a[1], elem<T>::size), a[1]); }
};
template <class T> struct conv<slice_mut<T>> {
    static constexpr uint8_t code = static_cast<uint8_t>(PPS_T_SLICE_MUT + elem<T>::code);
    static slice_mut<T> arg(pps_vm *vm, const uint32_t *a)
    {
        return slice_mut<T>(pps_arg_slice_mut(vm, a[0], a[1], elem<T>::size), a[1]);
    }
};

template <class T> struct cells { static constexpr unsigned long value = 1; };
template <class T> constexpr bool ok(pps_vm *, const uint32_t *) { return true; }
template <> inline bool ok<str>(pps_vm *vm, const uint32_t *a) { return pps_arg_str(vm, a[0], a[1]) != nullptr; }
template <> struct cells<str> { static constexpr unsigned long value = 2; };
#ifdef PPS_BIND_STRING_VIEW
template <> inline bool ok<std::string_view>(pps_vm *vm, const uint32_t *a) { return pps_arg_str(vm, a[0], a[1]) != nullptr; }
template <> struct cells<std::string_view> { static constexpr unsigned long value = 2; };
#endif

template <class T> struct cells<slice<T>> { static constexpr unsigned long value = 2; };
template <class T> struct cells<slice_mut<T>> { static constexpr unsigned long value = 2; };
/* ok は関数テンプレートの部分特殊化ができないので、型で振り分ける */
template <class T> struct check { static bool run(pps_vm *vm, const uint32_t *a) { return ok<T>(vm, a); } };
template <class T> struct check<slice<T>> {
    static bool run(pps_vm *vm, const uint32_t *a) { return pps_arg_slice(vm, a[0], a[1], elem<T>::size) != nullptr; }
};
template <class T> struct check<slice_mut<T>> {
    static bool run(pps_vm *vm, const uint32_t *a) { return pps_arg_slice_mut(vm, a[0], a[1], elem<T>::size) != nullptr; }
};

/* I 番目の引数のセルの位置（スライスは 2 セル） */
template <class... A> struct layout {
    static constexpr unsigned long c[sizeof...(A) + 1] = {cells<A>::value..., 0};
    static constexpr unsigned long at(unsigned long i)
    {
        unsigned long s = 0;
        for (unsigned long k = 0; k < i; k++) {
            s += c[k];
        }
        return s;
    }
    static constexpr unsigned long total = at(sizeof...(A));
};

template <class R> struct ret_conv {
    static constexpr uint8_t code = conv<R>::code;
    static constexpr uint8_t n_ret = 1;
};
template <> struct ret_conv<void> {
    static constexpr uint8_t code = PPS_T_VOID;
    static constexpr uint8_t n_ret = 0;
};
template <> struct ret_conv<pps_status> {
    static constexpr uint8_t code = PPS_T_VOID;
    static constexpr uint8_t n_ret = 0;
};

template <auto F, class R, class... A> struct thunk {
    using L = layout<A...>;
    static_assert(L::total <= 8, "a native function takes at most 8 argument cells (a slice is 2)");

    template <unsigned long... I>
    static pps_status call(pps_vm *vm, const uint32_t *args, uint32_t *ret, seq<I...>)
    {
        (void)vm;
        (void)args;
        (void)ret;
        if (!(true && ... && check<A>::run(vm, args + L::at(I)))) {
            return PPS_E_MEM;
        }
        if constexpr (same<R, void>::value) {
            F(conv<A>::arg(vm, args + L::at(I))...);
            return PPS_OK;
        } else if constexpr (same<R, pps_status>::value) {
            return F(conv<A>::arg(vm, args + L::at(I))...);
        } else {
            *ret = conv<R>::ret(F(conv<A>::arg(vm, args + L::at(I))...));
            return PPS_OK;
        }
    }
    static pps_status fn(pps_vm *vm, const uint32_t *args, uint32_t *ret)
    {
        return call(vm, args, ret, typename make_seq<sizeof...(A)>::type{});
    }
    static constexpr uint8_t codes[sizeof...(A) + 1] = {ret_conv<R>::code, conv<A>::code...};
};

template <auto F, class P> struct traits;
template <auto F, class R, class... A> struct traits<F, R (*)(A...)> {
    using type = thunk<F, R, A...>;
    static constexpr uint8_t n_args = static_cast<uint8_t>(layout<A...>::total);
    static constexpr uint8_t n_ret = ret_conv<R>::n_ret;
};
template <auto F, class R, class... A> struct traits<F, R (*)(A...) noexcept> : traits<F, R (*)(A...)> {};

/* 定義はない：constexpr の並べ替えでこれを呼ぶとコンパイルエラーになる */
void duplicate_native_name_hash();

} /* namespace detail */

/* 関数 F の登録表のエントリ（name は NULL、name_hash と sig は定数） */
template <auto F> constexpr pps_native_def def(const char *name)
{
    using T = detail::traits<F, decltype(F)>;
    return pps_native_def{nullptr, detail::fnv1a(name), T::n_args, T::n_ret, detail::sig(T::type::codes), &T::type::fn};
}

template <unsigned long N> struct table {
    pps_native_def v[N];
    constexpr const pps_native_def *data() const { return v; }
    constexpr uint16_t size() const { return static_cast<uint16_t>(N); }
    constexpr const pps_native_def *begin() const { return v; }
    constexpr const pps_native_def *end() const { return v + N; }
};

/* name_hash の昇順に並べた表（natives_sorted = 1 で使える）。ハッシュが重複するとコンパイルエラー */
template <unsigned long N> constexpr table<N> sorted(const pps_native_def (&defs)[N])
{
    static_assert(N <= 0xFFFFu, "too many native functions");
    table<N> t{};
    for (unsigned long i = 0; i < N; i++) {
        pps_native_def d = defs[i];
        unsigned long j = i;
        for (; j > 0 && t.v[j - 1].name_hash > d.name_hash; j--) {
            t.v[j] = t.v[j - 1];
        }
        if (j > 0 && t.v[j - 1].name_hash == d.name_hash) {
            detail::duplicate_native_name_hash(); /* 同じ名前（ハッシュ）が2つある */
        }
        t.v[j] = d;
    }
    return t;
}

} /* namespace pps */

#define PPS_BIND(f) (::pps::def<&f>(#f))
#define PPS_BIND_AS(name, f) (::pps::def<f>(name))

#endif /* PPS_BIND_HPP */
