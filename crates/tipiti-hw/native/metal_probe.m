// Cached Metal 4 compute pipelines: dedup prefilter, batch XXH64, and byte-plane transforms.
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <stdint.h>
#include <string.h>

static const char *kTipitiMSL =
    "#include <metal_stdlib>\n"
    "using namespace metal;\n"
    "static inline uint64_t rotl64(uint64_t x, uint r) { return (x << r) | (x >> (64u - r)); }\n"
    "static inline uint64_t rd64_le(device const uchar *p) {\n"
    "    return ((uint64_t)p[0]) | ((uint64_t)p[1] << 8) | ((uint64_t)p[2] << 16) | ((uint64_t)p[3] << 24) |\n"
    "           ((uint64_t)p[4] << 32) | ((uint64_t)p[5] << 40) | ((uint64_t)p[6] << 48) | ((uint64_t)p[7] << 56);\n"
    "}\n"
    "static inline uint32_t rd32_le(device const uchar *p) {\n"
    "    return ((uint32_t)p[0]) | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);\n"
    "}\n"
    "static inline uint64_t xxh_round(uint64_t acc, uint64_t inp) {\n"
    "    const uint64_t P1 = 0x9E3779B185EBCA87ULL, P2 = 0xC2B2AE3D27D4EB4FULL;\n"
    "    return rotl64(acc + inp * P2, 31u) * P1;\n"
    "}\n"
    "static inline uint64_t xxh_merge(uint64_t acc, uint64_t val) {\n"
    "    const uint64_t P1 = 0x9E3779B185EBCA87ULL, P4 = 0x85EBCA77C2B2AE63ULL;\n"
    "    return (acc ^ xxh_round(0ULL, val)) * P1 + P4;\n"
    "}\n"
    "static uint64_t xxh64_one(device const uchar *d, uint len, uint64_t seed) {\n"
    "    const uint64_t P1 = 0x9E3779B185EBCA87ULL, P2 = 0xC2B2AE3D27D4EB4FULL;\n"
    "    const uint64_t P3 = 0x165667B19E3779F9ULL, P4 = 0x85EBCA77C2B2AE63ULL, P5 = 0x27D4EB2F165667C5ULL;\n"
    "    uint i = 0u; uint64_t h;\n"
    "    if (len >= 32u) {\n"
    "        uint64_t v1 = seed + P1 + P2, v2 = seed + P2, v3 = seed, v4 = seed - P1;\n"
    "        while (i + 32u <= len) {\n"
    "            v1 = xxh_round(v1, rd64_le(d + i)); v2 = xxh_round(v2, rd64_le(d + i + 8u));\n"
    "            v3 = xxh_round(v3, rd64_le(d + i + 16u)); v4 = xxh_round(v4, rd64_le(d + i + 24u));\n"
    "            i += 32u;\n"
    "        }\n"
    "        h = rotl64(v1, 1u) + rotl64(v2, 7u) + rotl64(v3, 12u) + rotl64(v4, 18u);\n"
    "        h = xxh_merge(h, v1); h = xxh_merge(h, v2); h = xxh_merge(h, v3); h = xxh_merge(h, v4);\n"
    "    } else { h = seed + P5; }\n"
    "    h += (uint64_t)len;\n"
    "    while (i + 8u <= len) { h = rotl64(h ^ xxh_round(0ULL, rd64_le(d + i)), 27u) * P1 + P4; i += 8u; }\n"
    "    if (i + 4u <= len) { h = rotl64(h ^ ((uint64_t)rd32_le(d + i) * P1), 23u) * P2 + P3; i += 4u; }\n"
    "    while (i < len) { h = rotl64(h ^ ((uint64_t)d[i] * P5), 11u) * P1; i += 1u; }\n"
    "    h ^= h >> 33u; h *= P2; h ^= h >> 29u; h *= P3; h ^= h >> 32u;\n"
    "    return h;\n"
    "}\n"
    "kernel void dedup_fp(device const uint *in_w [[buffer(0)]], device uint *out_h [[buffer(1)]],\n"
    "                     constant uint &nchunks [[buffer(2)]], uint gid [[thread_position_in_grid]]) {\n"
    "    if (gid >= nchunks) return;\n"
    "    device const uint *w = in_w + ((ulong)gid * 64ul);\n"
    "    uint h = 0x811c9dc5u;\n"
    "    for (uint i = 0; i < 64; ++i) {\n"
    "        h = (h ^ w[i]) * 0x01000193u;\n"
    "        h = ((h << 13u) | (h >> 19u)) + 0x9e3779b9u;\n"
    "        h ^= (h >> 16);\n"
    "    }\n"
    "    out_h[gid] = h;\n"
    "}\n"
    "kernel void batch_xxh64(device const uchar *flat [[buffer(0)]], device const uint64_t *offs [[buffer(1)]],\n"
    "                        device const uint *lens [[buffer(2)]], device uint64_t *out_h1 [[buffer(3)]],\n"
    "                        device uint64_t *out_h2 [[buffer(4)]], constant uint &nblocks [[buffer(5)]],\n"
    "                        uint gid [[thread_position_in_grid]]) {\n"
    "    if (gid >= nblocks) return;\n"
    "    device const uchar *p = flat + offs[gid]; uint n = lens[gid];\n"
    "    out_h1[gid] = xxh64_one(p, n, 0ULL);\n"
    "    out_h2[gid] = xxh64_one(p, n, 0x9E3779B97F4A7C15ULL);\n"
    "}\n"
    "kernel void bf16_split(device const uchar *inp [[buffer(0)]], device uchar *exp_p [[buffer(1)]],\n"
    "                       device uchar *rest_p [[buffer(2)]], constant uint &nelems [[buffer(3)]],\n"
    "                       uint gid [[thread_position_in_grid]]) {\n"
    "    if (gid >= nelems) return;\n"
    "    ushort v = (ushort)inp[(ulong)gid * 2ul] | ((ushort)inp[(ulong)gid * 2ul + 1ul] << 8);\n"
    "    ushort r = (ushort)((v << 1) | (v >> 15));\n"
    "    exp_p[gid] = (uchar)(r >> 8);\n"
    "    rest_p[gid] = (uchar)(r & 0xFFu);\n"
    "}\n"
    "kernel void shuffle2_split(device const uchar *inp [[buffer(0)]], device uchar *p0 [[buffer(1)]],\n"
    "                           device uchar *p1 [[buffer(2)]], constant uint &nelems [[buffer(3)]],\n"
    "                           uint gid [[thread_position_in_grid]]) {\n"
    "    if (gid >= nelems) return;\n"
    "    ulong idx = (ulong)gid * 2ul;\n"
    "    p0[gid] = inp[idx];\n"
    "    p1[gid] = inp[idx + 1ul];\n"
    "}\n";

typedef struct {
    id<MTLDevice> dev;
    id<MTLCommandQueue> q;
    id<MTLComputePipelineState> pso_dedup;
    id<MTLComputePipelineState> pso_xxh64;
    id<MTLComputePipelineState> pso_bf16;
    id<MTLComputePipelineState> pso_shuf2;
    int ok;
} TipitiMetalCtx;

static TipitiMetalCtx *metal_ctx(void) {
    static TipitiMetalCtx ctx;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        @autoreleasepool {
            ctx.dev = MTLCreateSystemDefaultDevice();
            if (!ctx.dev) return;
            NSError *err = nil;
            id<MTLLibrary> lib = [ctx.dev newLibraryWithSource:[NSString stringWithUTF8String:kTipitiMSL] options:nil error:&err];
            if (!lib) return;
            ctx.pso_dedup = [ctx.dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"dedup_fp"] error:&err];
            ctx.pso_xxh64 = [ctx.dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"batch_xxh64"] error:&err];
            ctx.pso_bf16  = [ctx.dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"bf16_split"] error:&err];
            ctx.pso_shuf2 = [ctx.dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"shuffle2_split"] error:&err];
            ctx.q = [ctx.dev newCommandQueue];
            if (ctx.q && ctx.pso_dedup && ctx.pso_xxh64 && ctx.pso_bf16 && ctx.pso_shuf2) ctx.ok = 1;
        }
    });
    return ctx.ok ? &ctx : NULL;
}

static double run_timed(int timed_runs, void (^encode)(id<MTLComputeCommandEncoder> enc), id<MTLCommandQueue> q) {
    int runs = timed_runs < 1 ? 1 : timed_runs;
    double best = 1e9;
    for (int r = 0; r < runs; ++r) {
        CFAbsoluteTime t0 = CFAbsoluteTimeGetCurrent();
        id<MTLCommandBuffer> cb = [q commandBuffer];
        id<MTLComputeCommandEncoder> enc = [cb computeCommandEncoder];
        encode(enc);
        [enc endEncoding];
        [cb commit];
        [cb waitUntilCompleted];
        double ms = (CFAbsoluteTimeGetCurrent() - t0) * 1000.0;
        if (runs == 1 || (r > 0 && ms < best)) best = ms;
    }
    return best;
}

static void dispatch_1d(id<MTLComputeCommandEncoder> enc, id<MTLComputePipelineState> pso, uint32_t count) {
    NSUInteger tg = pso.maxTotalThreadsPerThreadgroup > 256 ? 256 : pso.maxTotalThreadsPerThreadgroup;
    if (tg > count) tg = count;
    if (tg == 0) tg = 1;
    [enc dispatchThreads:MTLSizeMake(count, 1, 1) threadsPerThreadgroup:MTLSizeMake(tg, 1, 1)];
}

int tipiti_hw_metal_info(char *name_buf, size_t name_cap, uint32_t *unified_mem, uint64_t *max_ws) {
    @autoreleasepool {
        TipitiMetalCtx *c = metal_ctx();
        if (!c) return -1;
        if (name_buf && name_cap > 0) {
            strncpy(name_buf, c->dev.name.UTF8String, name_cap - 1);
            name_buf[name_cap - 1] = '\0';
        }
        if (unified_mem) *unified_mem = c->dev.hasUnifiedMemory ? 1u : 0u;
        if (max_ws) *max_ws = (uint64_t)c->dev.recommendedMaxWorkingSetSize;
        return 0;
    }
}

int tipiti_hw_metal_dedup(const uint32_t *in_ptr, size_t in_len, uint32_t *out_ptr,
                          uint32_t nchunks, int timed_runs, double *gpu_ms_out) {
    @autoreleasepool {
        TipitiMetalCtx *c = metal_ctx();
        if (!c || nchunks == 0) return -1;
        id<MTLBuffer> b_in = [c->dev newBufferWithBytesNoCopy:(void *)in_ptr length:in_len options:MTLResourceStorageModeShared deallocator:nil];
        id<MTLBuffer> b_out = [c->dev newBufferWithBytesNoCopy:(void *)out_ptr length:(size_t)nchunks * 4 options:MTLResourceStorageModeShared deallocator:nil];
        if (!b_in || !b_out) return -2;
        double ms = run_timed(timed_runs, ^(id<MTLComputeCommandEncoder> enc) {
            [enc setComputePipelineState:c->pso_dedup];
            [enc setBuffer:b_in offset:0 atIndex:0];
            [enc setBuffer:b_out offset:0 atIndex:1];
            [enc setBytes:&nchunks length:sizeof(nchunks) atIndex:2];
            dispatch_1d(enc, c->pso_dedup, nchunks);
        }, c->q);
        if (gpu_ms_out) *gpu_ms_out = ms;
        return 0;
    }
}

int tipiti_hw_metal_batch_xxh64(const uint8_t *flat_ptr, size_t flat_len, const uint64_t *offs_ptr,
                                const uint32_t *lens_ptr, uint32_t nblocks, uint64_t *out_h1,
                                uint64_t *out_h2, int timed_runs, double *gpu_ms_out) {
    @autoreleasepool {
        TipitiMetalCtx *c = metal_ctx();
        if (!c || nblocks == 0) return -1;
        size_t flen = flat_len > 0 ? flat_len : 16384;
        id<MTLBuffer> b_flat = [c->dev newBufferWithBytesNoCopy:(void *)flat_ptr length:flen options:MTLResourceStorageModeShared deallocator:nil];
        id<MTLBuffer> b_off = [c->dev newBufferWithBytes:offs_ptr length:(size_t)nblocks * 8 options:MTLResourceStorageModeShared];
        id<MTLBuffer> b_len = [c->dev newBufferWithBytes:lens_ptr length:(size_t)nblocks * 4 options:MTLResourceStorageModeShared];
        id<MTLBuffer> b_h1 = [c->dev newBufferWithLength:(size_t)nblocks * 8 options:MTLResourceStorageModeShared];
        id<MTLBuffer> b_h2 = [c->dev newBufferWithLength:(size_t)nblocks * 8 options:MTLResourceStorageModeShared];
        if (!b_flat || !b_off || !b_len || !b_h1 || !b_h2) return -2;
        double ms = run_timed(timed_runs, ^(id<MTLComputeCommandEncoder> enc) {
            [enc setComputePipelineState:c->pso_xxh64];
            [enc setBuffer:b_flat offset:0 atIndex:0];
            [enc setBuffer:b_off offset:0 atIndex:1];
            [enc setBuffer:b_len offset:0 atIndex:2];
            [enc setBuffer:b_h1 offset:0 atIndex:3];
            [enc setBuffer:b_h2 offset:0 atIndex:4];
            [enc setBytes:&nblocks length:sizeof(nblocks) atIndex:5];
            dispatch_1d(enc, c->pso_xxh64, nblocks);
        }, c->q);
        memcpy(out_h1, b_h1.contents, (size_t)nblocks * 8);
        memcpy(out_h2, b_h2.contents, (size_t)nblocks * 8);
        if (gpu_ms_out) *gpu_ms_out = ms;
        return 0;
    }
}

static int metal_split2(id<MTLComputePipelineState> pso, const uint8_t *in_ptr, size_t in_len,
                        uint8_t *p0_ptr, uint8_t *p1_ptr, uint32_t nelems, int timed_runs, double *gpu_ms_out) {
    @autoreleasepool {
        TipitiMetalCtx *c = metal_ctx();
        if (!c || nelems == 0) return -1;
        size_t out_len = ((size_t)nelems + 16383u) & ~(size_t)16383u;
        id<MTLBuffer> b_in = [c->dev newBufferWithBytesNoCopy:(void *)in_ptr length:in_len options:MTLResourceStorageModeShared deallocator:nil];
        id<MTLBuffer> b_p0 = [c->dev newBufferWithBytesNoCopy:(void *)p0_ptr length:out_len options:MTLResourceStorageModeShared deallocator:nil];
        id<MTLBuffer> b_p1 = [c->dev newBufferWithBytesNoCopy:(void *)p1_ptr length:out_len options:MTLResourceStorageModeShared deallocator:nil];
        if (!b_in || !b_p0 || !b_p1) return -2;
        double ms = run_timed(timed_runs, ^(id<MTLComputeCommandEncoder> enc) {
            [enc setComputePipelineState:pso];
            [enc setBuffer:b_in offset:0 atIndex:0];
            [enc setBuffer:b_p0 offset:0 atIndex:1];
            [enc setBuffer:b_p1 offset:0 atIndex:2];
            [enc setBytes:&nelems length:sizeof(nelems) atIndex:3];
            dispatch_1d(enc, pso, nelems);
        }, c->q);
        if (gpu_ms_out) *gpu_ms_out = ms;
        return 0;
    }
}

int tipiti_hw_metal_bf16_split(const uint8_t *in_ptr, size_t in_len, uint8_t *exp_ptr,
                               uint8_t *rest_ptr, uint32_t nelems, int timed_runs, double *gpu_ms_out) {
    TipitiMetalCtx *c = metal_ctx();
    return c ? metal_split2(c->pso_bf16, in_ptr, in_len, exp_ptr, rest_ptr, nelems, timed_runs, gpu_ms_out) : -1;
}

int tipiti_hw_metal_shuffle2_split(const uint8_t *in_ptr, size_t in_len, uint8_t *p0_ptr,
                                   uint8_t *p1_ptr, uint32_t nelems, int timed_runs, double *gpu_ms_out) {
    TipitiMetalCtx *c = metal_ctx();
    return c ? metal_split2(c->pso_shuf2, in_ptr, in_len, p0_ptr, p1_ptr, nelems, timed_runs, gpu_ms_out) : -1;
}
