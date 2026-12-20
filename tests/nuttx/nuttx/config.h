/* NuttX ポート（vm/port/nuttx）を PC 上でビルドして試すための、nuttx/config.h の代わり。
 * 値は vm/port/nuttx/Kconfig の既定値と同じにする。 */
#define CONFIG_PPS_STACK_CELLS     256
#define CONFIG_PPS_MAX_FRAMES      32
#define CONFIG_PPS_RAM_SIZE        8192
#ifdef CONFIG_PPS_MATH_LIBM
#define CONFIG_PPS_MAX_SLOTS       40   /* build.sh の PPS_MATH_LIBM=1 と同じ */
#else
#define CONFIG_PPS_MAX_SLOTS       16
#endif
#define CONFIG_PPS_VERIFY_BUF_SIZE 2048
#define CONFIG_PPS_MODULE_MAX      16384
