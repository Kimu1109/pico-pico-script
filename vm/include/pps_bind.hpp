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
 * 表の name は NULL（名前の文字列を Flash に置かない）。標準ライブラリのヘッダは使わない（フリースタンディング向け）。
 * 例外・RTTI は使わない（-fno-exceptions -fno-rtti で使える）。
 *
 * 型の対応：bool、8/16/32 ビットの整数（int・long などの別名も幅と符号で決まる）、float、
 * const char *（str、引数のみ。不正な ref ならサンクが PPS_E_MEM を返す）。戻り値は void、上の型（str を除く）、
 * または pps_status（戻り値なしのネイティブとして扱い、PPS_OK 以外でスクリプトを止める）。
 */
#ifndef PPS_BIND_HPP
#define PPS_BIND_HPP

#if !defined(__cplusplus) || __cplusplus < 201703L
#error "pps_bind.hpp needs C++17"
#endif

#include "pps_bind.h"

namespace pps {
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
    static T arg(pps_vm *, uint32_t v) { return static_cast<T>(pps_arg_i8(v)); }
    static uint32_t ret(T x) { return pps_ret_i8(static_cast<int8_t>(x)); }
};
template <class T> struct int_conv<T, 1, false> {
    static constexpr uint8_t code = PPS_T_U8;
    static T arg(pps_vm *, uint32_t v) { return static_cast<T>(pps_arg_u8(v)); }
    static uint32_t ret(T x) { return pps_ret_u8(static_cast<uint8_t>(x)); }
};
template <class T> struct int_conv<T, 2, true> {
    static constexpr uint8_t code = PPS_T_I16;
    static T arg(pps_vm *, uint32_t v) { return static_cast<T>(pps_arg_i16(v)); }
    static uint32_t ret(T x) { return pps_ret_i16(static_cast<int16_t>(x)); }
};
template <class T> struct int_conv<T, 2, false> {
    static constexpr uint8_t code = PPS_T_U16;
    static T arg(pps_vm *, uint32_t v) { return static_cast<T>(pps_arg_u16(v)); }
    static uint32_t ret(T x) { return pps_ret_u16(static_cast<uint16_t>(x)); }
};
template <class T> struct int_conv<T, 4, true> {
    static constexpr uint8_t code = PPS_T_I32;
    static T arg(pps_vm *, uint32_t v) { return static_cast<T>(pps_arg_i32(v)); }
    static uint32_t ret(T x) { return pps_ret_i32(static_cast<int32_t>(x)); }
};
template <class T> struct int_conv<T, 4, false> {
    static constexpr uint8_t code = PPS_T_U32;
    static T arg(pps_vm *, uint32_t v) { return static_cast<T>(pps_arg_u32(v)); }
    static uint32_t ret(T x) { return pps_ret_u32(static_cast<uint32_t>(x)); }
};

/* 型ごとの変換。整数型は幅と符号で決まり、それ以外で下に無い型（64 ビット整数、double、ポインタなど）は
 * 使ったところでコンパイルエラーになる。plain char は符号が処理系で違うので使えない（int8_t / uint8_t を使う） */
template <class T> struct conv : int_conv<T> {};
template <> struct conv<char>;
template <> struct conv<bool> {
    static constexpr uint8_t code = PPS_T_BOOL;
    static bool arg(pps_vm *, uint32_t v) { return pps_arg_bool(v); }
    static uint32_t ret(bool b) { return pps_ret_bool(b); }
};
template <> struct conv<float> {
    static constexpr uint8_t code = PPS_T_F32;
    static float arg(pps_vm *, uint32_t v) { return pps_arg_f32(v); }
    static uint32_t ret(float f) { return pps_ret_f32(f); }
};
template <> struct conv<const char *> {
    static constexpr uint8_t code = PPS_T_STR;
    /* 呼び出しの前に ok で確かめてあるので NULL にはならない */
    static const char *arg(pps_vm *vm, uint32_t v) { return pps_arg_str(vm, v); }
};
/* 値渡しの const（f(const int x)）は関数の型に現れないので扱わなくてよい */

template <class T> constexpr bool ok(pps_vm *, uint32_t) { return true; }
template <> inline bool ok<const char *>(pps_vm *vm, uint32_t v) { return pps_arg_str(vm, v) != nullptr; }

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
    static_assert(sizeof...(A) <= 8, "a native function takes at most 8 arguments");

    template <unsigned long... I>
    static pps_status call(pps_vm *vm, const uint32_t *args, uint32_t *ret, seq<I...>)
    {
        (void)vm;
        (void)args;
        (void)ret;
        if (!(true && ... && ok<A>(vm, args[I]))) {
            return PPS_E_MEM;
        }
        if constexpr (same<R, void>::value) {
            F(conv<A>::arg(vm, args[I])...);
            return PPS_OK;
        } else if constexpr (same<R, pps_status>::value) {
            return F(conv<A>::arg(vm, args[I])...);
        } else {
            *ret = conv<R>::ret(F(conv<A>::arg(vm, args[I])...));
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
    static constexpr uint8_t n_args = sizeof...(A);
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
