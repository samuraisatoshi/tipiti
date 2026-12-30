// OS RAM and free-disk probes for Unix platforms (macOS and Linux).
#include <stdint.h>
#include <stddef.h>

#if defined(__APPLE__)
#include <sys/sysctl.h>
#include <sys/statvfs.h>
#include <mach/mach.h>
#include <stdlib.h>

uint64_t tipiti_hw_total_ram_bytes(void) {
    uint64_t mem = 0;
    size_t len = sizeof(mem);
    if (sysctlbyname("hw.memsize", &mem, &len, NULL, 0) == 0) {
        return mem;
    }
    return 0;
}

uint64_t tipiti_hw_available_ram_bytes(void) {
    vm_size_t page_size = 0;
    mach_port_t host = mach_host_self();
    if (host_page_size(host, &page_size) == KERN_SUCCESS) {
        vm_statistics64_data_t vm;
        mach_msg_type_number_t count = HOST_VM_INFO64_COUNT;
        if (host_statistics64(host, HOST_VM_INFO64, (host_info64_t)&vm, &count) == KERN_SUCCESS) {
            uint64_t avail_pages = (uint64_t)vm.free_count + (uint64_t)vm.inactive_count + (uint64_t)vm.speculative_count;
            return avail_pages * (uint64_t)page_size;
        }
    }
    return tipiti_hw_total_ram_bytes() / 2;
}

double tipiti_hw_load_avg_1m(void) {
    double avg[1] = {-1.0};
    return getloadavg(avg, 1) == 1 ? avg[0] : -1.0;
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
#include <stdlib.h>
#include <sys/statvfs.h>

uint64_t tipiti_hw_total_ram_bytes(void) {
    long pages = sysconf(_SC_PHYS_PAGES);
    long psize = sysconf(_SC_PAGE_SIZE);
    if (pages > 0 && psize > 0) {
        return (uint64_t)pages * (uint64_t)psize;
    }
    return 0;
}

uint64_t tipiti_hw_available_ram_bytes(void) {
    long pages = sysconf(_SC_AVPHYS_PAGES);
    long psize = sysconf(_SC_PAGE_SIZE);
    if (pages > 0 && psize > 0) {
        return (uint64_t)pages * (uint64_t)psize;
    }
    return tipiti_hw_total_ram_bytes() / 2;
}

double tipiti_hw_load_avg_1m(void) {
    double avg[1] = {-1.0};
    return getloadavg(avg, 1) == 1 ? avg[0] : -1.0;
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
