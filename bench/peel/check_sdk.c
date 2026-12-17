// Compile only, with xcrun clang -fsyntax-only bench/peel/check_sdk.c
#include <mach/mach.h>
#include <stddef.h>
#include <sys/resource.h>

_Static_assert(RUSAGE_INFO_V6 == 6, "usage flavor");
_Static_assert(sizeof(struct rusage_info_v6) == 464, "usage size");
_Static_assert(offsetof(struct rusage_info_v6, ri_energy_nj) == 42 * 8, "energy offset");
_Static_assert(TASK_POWER_INFO_V2 == 26 && TASK_POWER_INFO_V2_COUNT <= 26, "task power layout");
_Static_assert(offsetof(task_power_info_v2_data_t, gpu_energy.task_gpu_utilisation) == 6 * 8, "GPU offset");
