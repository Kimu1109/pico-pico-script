/*
 * natives.c — print_i32 / print_u32 / print_str / assert（DESIGN.md §8）
 *              test_add（戻り値のあるネイティブ呼び出しのテスト用）
 *
 * ポート側なので stdio を使ってよい（VM 本体では禁止）。
 */
#include <inttypes.h>
#include <stdio.h>

#include "natives.h"

static pps_status n_print_i32(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    /* 2 の補数の u32 → i32 を、実装定義の変換に頼らず行う */
    if (args[0] & 0x80000000u) {
        printf("-%" PRIu32 "\n", (uint32_t)(~args[0] + 1u));
    } else {
        printf("%" PRIu32 "\n", args[0]);
    }
    return PPS_OK;
}

static pps_status n_print_u32(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    printf("%" PRIu32 "\n", args[0]);
    return PPS_OK;
}

static pps_status n_print_str(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    uint16_t len;
    const char *s = pps_rom_str(vm, args[0], &len);
    (void)ret;
    if (s == NULL) {
        return PPS_E_MEM;
    }
    fwrite(s, 1, len, stdout);
    fputc('\n', stdout);
    return PPS_OK;
}

static pps_status n_assert(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    if (args[0] == 0u) {
        fflush(stdout);
        fprintf(stderr, "assertion failed\n");
        return PPS_E_TRAP;
    }
    return PPS_OK;
}

static pps_status n_test_add(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = args[0] + args[1];
    return PPS_OK;
}

static pps_native_def natives[] = {
    { "print_i32", 0, 1, 0, n_print_i32 },
    { "print_u32", 0, 1, 0, n_print_u32 },
    { "print_str", 0, 1, 0, n_print_str },
    { "assert",    0, 1, 0, n_assert    },
    { "test_add",  0, 2, 1, n_test_add  },
};

const pps_native_def *pps_posix_natives(uint16_t *n)
{
    size_t i;
    for (i = 0; i < sizeof(natives) / sizeof(natives[0]); i++) {
        natives[i].name_hash = pps_fnv1a(natives[i].name);
    }
    *n = (uint16_t)(sizeof(natives) / sizeof(natives[0]));
    return natives;
}
