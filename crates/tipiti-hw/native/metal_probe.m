#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <stdint.h>
#include <string.h>

static const char *kDedupMSL =
    "#include <metal_stdlib>\n"
    "using namespace metal;\n"
    "kernel void dedup_fp(device const uint *in_w [[buffer(0)]],\n"
    "                     device uint *out_h [[buffer(1)]],\n"
    "                     constant uint &nchunks [[buffer(2)]],\n"
    "                     uint gid [[thread_position_in_grid]]) {\n"
    "    if (gid >= nchunks) return;\n"
    "    device const uint *w = in_w + ((ulong)gid * 64ul);\n"
    "    uint h = 0x811c9dc5u;\n"
    "    for (uint i = 0; i < 64; ++i) {\n"
    "        h = (h ^ w[i]) * 0x01000193u;\n"
    "        h = ((h << 13u) | (h >> 19u)) + 0x9e3779b9u;\n"
    "        h ^= (h >> 16);\n"
    "    }\n"
    "    out_h[gid] = h;\n"
    "}\n";

int tipiti_hw_metal_probe(char *name_buf, size_t name_cap, uint32_t *unified_mem,
                        const uint32_t *in_ptr, size_t in_len, uint32_t *out_ptr,
                        uint32_t nchunks, double *gpu_ms_out) {
    @autoreleasepool {
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        if (!dev) return -1;
        if (name_buf && name_cap > 0) {
            strncpy(name_buf, dev.name.UTF8String, name_cap - 1);
            name_buf[name_cap - 1] = '\0';
        }
        if (unified_mem) {
            *unified_mem = dev.hasUnifiedMemory ? 1u : 0u;
        }
        NSError *err = nil;
        id<MTLLibrary> lib = [dev newLibraryWithSource:[NSString stringWithUTF8String:kDedupMSL] options:nil error:&err];
        if (!lib) return -2;
        id<MTLFunction> fn = [lib newFunctionWithName:@"dedup_fp"];
        id<MTLComputePipelineState> pso = [dev newComputePipelineStateWithFunction:fn error:&err];
        if (!pso) return -3;
        id<MTLCommandQueue> q = [dev newCommandQueue];
        id<MTLBuffer> b_in = [dev newBufferWithBytesNoCopy:(void *)in_ptr length:in_len options:MTLResourceStorageModeShared deallocator:nil];
        id<MTLBuffer> b_out = [dev newBufferWithBytesNoCopy:(void *)out_ptr length:(size_t)nchunks * sizeof(uint32_t) options:MTLResourceStorageModeShared deallocator:nil];
        if (!b_in || !b_out) return -4;

        // Warm-up + timed dispatch
        double best = 1e9;
        for (int run = 0; run < 3; ++run) {
            CFAbsoluteTime t0 = CFAbsoluteTimeGetCurrent();
            id<MTLCommandBuffer> cb = [q commandBuffer];
            id<MTLComputeCommandEncoder> enc = [cb computeCommandEncoder];
            [enc setComputePipelineState:pso];
            [enc setBuffer:b_in offset:0 atIndex:0];
            [enc setBuffer:b_out offset:0 atIndex:1];
            [enc setBytes:&nchunks length:sizeof(nchunks) atIndex:2];
            NSUInteger tg = pso.maxTotalThreadsPerThreadgroup > 256 ? 256 : pso.maxTotalThreadsPerThreadgroup;
            [enc dispatchThreads:MTLSizeMake(nchunks, 1, 1) threadsPerThreadgroup:MTLSizeMake(tg, 1, 1)];
            [enc endEncoding];
            [cb commit];
            [cb waitUntilCompleted];
            double ms = (CFAbsoluteTimeGetCurrent() - t0) * 1000.0;
            if (run > 0 && ms < best) best = ms;
        }
        if (gpu_ms_out) *gpu_ms_out = best;
        return 0;
    }
}
