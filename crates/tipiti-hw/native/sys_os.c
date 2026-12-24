// OS RAM and free-disk probes for Unix platforms (macOS and Linux).
#include <stdint.h>
#include <stddef.h>

#if defined(__APPLE__)
#include <sys/sysctl.h>
#include <sys/statvfs.h>

uint64_t tipiti_hw_total_ram_bytes(void) {
    uint64_t mem = 0;
    size_t len = sizeof(mem);
    if (sysctlbyname("hw.memsize", &mem, &len, NULL, 0) == 0) {
        return mem;
    }
    return 0;
}

int tipiti_hw_free_disk_bytes(const char *path, uint64_t *out_bytes) {
    struct statvfs st;
    if (!path || !out_bytes) return -1;
    if (statvfs(path, &st) != 0) return -2;
    *out_bytes = (uint64_t)st.f_bavail * (uint64_t)st.f_frsize;
    return 0;
}

#elif defined(__linux__)
#include <unistd.h>
#include <sys/statvfs.h>

uint64_t tipiti_hw_total_ram_bytes(void) {
    long pages = sysconf(_SC_PHYS_PAGES);
    long psize = sysconf(_SC_PAGE_SIZE);
    if (pages > 0 && psize > 0) {
        return (uint64_t)pages * (uint64_t)psize;
    }
    return 0;
}

int tipiti_hw_free_disk_bytes(const char *path, uint64_t *out_bytes) {
    struct statvfs st;
    if (!path || !out_bytes) return -1;
    if (statvfs(path, &st) != 0) return -2;
    *out_bytes = (uint64_t)st.f_bavail * (uint64_t)st.f_frsize;
    return 0;
}
#endif

#if defined(__APPLE__) || defined(__linux__)
#include <signal.h>
static volatile sig_atomic_t g_tipiti_stop = 0;
static void tipiti_on_sig(int sig) { (void)sig; g_tipiti_stop = 1; }
void tipiti_hw_install_stop_handler(void) {
    g_tipiti_stop = 0;
    signal(SIGINT, tipiti_on_sig);
    signal(SIGTERM, tipiti_on_sig);
}
int tipiti_hw_stop_requested(void) { return (int)g_tipiti_stop; }
#endif
