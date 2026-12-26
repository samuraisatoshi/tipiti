// x86_64 SSE2 and runtime AVX2 tensor plane split/join kernels.
use std::arch::x86_64::*;

#[inline(always)]
pub(super) fn part1by1(mut x: u32) -> u32 {
    x = (x | (x << 8)) & 0x00FF_00FF;
    x = (x | (x << 4)) & 0x0F0F_0F0F;
    x = (x | (x << 2)) & 0x3333_3333;
    (x | (x << 1)) & 0x5555_5555
}

#[target_feature(enable = "avx2")]
pub(super) unsafe fn split_bf16_avx2(body: &[u8], exp: &mut [u8], rest: &mut [u8], n: usize) -> usize {
    unsafe {
        let m = _mm256_set1_epi16(0x00FF);
        let mut i = 0usize;
        while i + 32 <= n {
            let v0 = _mm256_loadu_si256(body.as_ptr().add(i * 2) as *const __m256i);
            let v1 = _mm256_loadu_si256(body.as_ptr().add(i * 2 + 32) as *const __m256i);
            let r0 = _mm256_or_si256(_mm256_slli_epi16::<1>(v0), _mm256_srli_epi16::<15>(v0));
            let r1 = _mm256_or_si256(_mm256_slli_epi16::<1>(v1), _mm256_srli_epi16::<15>(v1));
            let lo = _mm256_permute4x64_epi64::<0xD8>(_mm256_packus_epi16(_mm256_and_si256(r0, m), _mm256_and_si256(r1, m)));
            let hi = _mm256_permute4x64_epi64::<0xD8>(_mm256_packus_epi16(_mm256_srli_epi16::<8>(r0), _mm256_srli_epi16::<8>(r1)));
            _mm256_storeu_si256(rest.as_mut_ptr().add(i) as *mut __m256i, lo);
            _mm256_storeu_si256(exp.as_mut_ptr().add(i) as *mut __m256i, hi);
            i += 32;
        }
        i
    }
}

pub(super) unsafe fn split_bf16_sse2(body: &[u8], exp: &mut [u8], rest: &mut [u8], n: usize) -> usize {
    unsafe {
        let m = _mm_set1_epi16(0x00FF);
        let mut i = 0usize;
        while i + 16 <= n {
            let v0 = _mm_loadu_si128(body.as_ptr().add(i * 2) as *const __m128i);
            let v1 = _mm_loadu_si128(body.as_ptr().add(i * 2 + 16) as *const __m128i);
            let r0 = _mm_or_si128(_mm_slli_epi16::<1>(v0), _mm_srli_epi16::<15>(v0));
            let r1 = _mm_or_si128(_mm_slli_epi16::<1>(v1), _mm_srli_epi16::<15>(v1));
            _mm_storeu_si128(rest.as_mut_ptr().add(i) as *mut __m128i, _mm_packus_epi16(_mm_and_si128(r0, m), _mm_and_si128(r1, m)));
            _mm_storeu_si128(exp.as_mut_ptr().add(i) as *mut __m128i, _mm_packus_epi16(_mm_srli_epi16::<8>(r0), _mm_srli_epi16::<8>(r1)));
            i += 16;
        }
        i
    }
}

#[target_feature(enable = "avx2")]
pub(super) unsafe fn join_bf16_avx2(exp: &[u8], rest: &[u8], out: &mut [u8], n: usize) -> usize {
    unsafe {
        let mut i = 0usize;
        while i + 32 <= n {
            let r = _mm256_permute4x64_epi64::<0xD8>(_mm256_loadu_si256(rest.as_ptr().add(i) as *const __m256i));
            let e = _mm256_permute4x64_epi64::<0xD8>(_mm256_loadu_si256(exp.as_ptr().add(i) as *const __m256i));
            let v0 = _mm256_unpacklo_epi8(r, e);
            let v1 = _mm256_unpackhi_epi8(r, e);
            _mm256_storeu_si256(out.as_mut_ptr().add(i * 2) as *mut __m256i, _mm256_or_si256(_mm256_srli_epi16::<1>(v0), _mm256_slli_epi16::<15>(v0)));
            _mm256_storeu_si256(out.as_mut_ptr().add(i * 2 + 32) as *mut __m256i, _mm256_or_si256(_mm256_srli_epi16::<1>(v1), _mm256_slli_epi16::<15>(v1)));
            i += 32;
        }
        i
    }
}

pub(super) unsafe fn join_bf16_sse2(exp: &[u8], rest: &[u8], out: &mut [u8], n: usize) -> usize {
    unsafe {
        let mut i = 0usize;
        while i + 16 <= n {
            let r = _mm_loadu_si128(rest.as_ptr().add(i) as *const __m128i);
            let e = _mm_loadu_si128(exp.as_ptr().add(i) as *const __m128i);
            let (v0, v1) = (_mm_unpacklo_epi8(r, e), _mm_unpackhi_epi8(r, e));
            _mm_storeu_si128(out.as_mut_ptr().add(i * 2) as *mut __m128i, _mm_or_si128(_mm_srli_epi16::<1>(v0), _mm_slli_epi16::<15>(v0)));
            _mm_storeu_si128(out.as_mut_ptr().add(i * 2 + 16) as *mut __m128i, _mm_or_si128(_mm_srli_epi16::<1>(v1), _mm_slli_epi16::<15>(v1)));
            i += 16;
        }
        i
    }
}

#[target_feature(enable = "avx2")]
pub(super) unsafe fn split_s2_avx2(body: &[u8], p0: &mut [u8], p1: &mut [u8], n: usize) -> usize {
    unsafe {
        let m = _mm256_set1_epi16(0x00FF);
        let mut i = 0usize;
        while i + 32 <= n {
            let v0 = _mm256_loadu_si256(body.as_ptr().add(i * 2) as *const __m256i);
            let v1 = _mm256_loadu_si256(body.as_ptr().add(i * 2 + 32) as *const __m256i);
            let lo = _mm256_permute4x64_epi64::<0xD8>(_mm256_packus_epi16(_mm256_and_si256(v0, m), _mm256_and_si256(v1, m)));
            let hi = _mm256_permute4x64_epi64::<0xD8>(_mm256_packus_epi16(_mm256_srli_epi16::<8>(v0), _mm256_srli_epi16::<8>(v1)));
            _mm256_storeu_si256(p0.as_mut_ptr().add(i) as *mut __m256i, lo);
            _mm256_storeu_si256(p1.as_mut_ptr().add(i) as *mut __m256i, hi);
            i += 32;
        }
        i
    }
}

pub(super) unsafe fn split_s2_sse2(body: &[u8], p0: &mut [u8], p1: &mut [u8], n: usize) -> usize {
    unsafe {
        let m = _mm_set1_epi16(0x00FF);
        let mut i = 0usize;
        while i + 16 <= n {
            let v0 = _mm_loadu_si128(body.as_ptr().add(i * 2) as *const __m128i);
            let v1 = _mm_loadu_si128(body.as_ptr().add(i * 2 + 16) as *const __m128i);
            _mm_storeu_si128(p0.as_mut_ptr().add(i) as *mut __m128i, _mm_packus_epi16(_mm_and_si128(v0, m), _mm_and_si128(v1, m)));
            _mm_storeu_si128(p1.as_mut_ptr().add(i) as *mut __m128i, _mm_packus_epi16(_mm_srli_epi16::<8>(v0), _mm_srli_epi16::<8>(v1)));
            i += 16;
        }
        i
    }
}

#[target_feature(enable = "avx2")]
pub(super) unsafe fn join_s2_avx2(p0: &[u8], p1: &[u8], out: &mut [u8], n: usize) -> usize {
    unsafe {
        let mut i = 0usize;
        while i + 32 <= n {
            let a = _mm256_permute4x64_epi64::<0xD8>(_mm256_loadu_si256(p0.as_ptr().add(i) as *const __m256i));
            let b = _mm256_permute4x64_epi64::<0xD8>(_mm256_loadu_si256(p1.as_ptr().add(i) as *const __m256i));
            _mm256_storeu_si256(out.as_mut_ptr().add(i * 2) as *mut __m256i, _mm256_unpacklo_epi8(a, b));
            _mm256_storeu_si256(out.as_mut_ptr().add(i * 2 + 32) as *mut __m256i, _mm256_unpackhi_epi8(a, b));
            i += 32;
        }
        i
    }
}

pub(super) unsafe fn join_s2_sse2(p0: &[u8], p1: &[u8], out: &mut [u8], n: usize) -> usize {
    unsafe {
        let mut i = 0usize;
        while i + 16 <= n {
            let a = _mm_loadu_si128(p0.as_ptr().add(i) as *const __m128i);
            let b = _mm_loadu_si128(p1.as_ptr().add(i) as *const __m128i);
            _mm_storeu_si128(out.as_mut_ptr().add(i * 2) as *mut __m128i, _mm_unpacklo_epi8(a, b));
            _mm_storeu_si128(out.as_mut_ptr().add(i * 2 + 16) as *mut __m128i, _mm_unpackhi_epi8(a, b));
            i += 16;
        }
        i
    }
}

#[inline(always)]
unsafe fn sse2_transpose4x16(
    r0: __m128i, r1: __m128i, r2: __m128i, r3: __m128i,
) -> (__m128i, __m128i, __m128i, __m128i) {
    unsafe {
        let m = _mm_set1_epi16(0x00FF);
        let e01 = _mm_packus_epi16(_mm_and_si128(r0, m), _mm_and_si128(r1, m));
        let e23 = _mm_packus_epi16(_mm_and_si128(r2, m), _mm_and_si128(r3, m));
        let o01 = _mm_packus_epi16(_mm_srli_epi16::<8>(r0), _mm_srli_epi16::<8>(r1));
        let o23 = _mm_packus_epi16(_mm_srli_epi16::<8>(r2), _mm_srli_epi16::<8>(r3));
        (
            _mm_packus_epi16(_mm_and_si128(e01, m), _mm_and_si128(e23, m)),
            _mm_packus_epi16(_mm_and_si128(o01, m), _mm_and_si128(o23, m)),
            _mm_packus_epi16(_mm_srli_epi16::<8>(e01), _mm_srli_epi16::<8>(e23)),
            _mm_packus_epi16(_mm_srli_epi16::<8>(o01), _mm_srli_epi16::<8>(o23)),
        )
    }
}

#[inline(always)]
unsafe fn sse2_untranspose4x16(
    b0: __m128i, b1: __m128i, b2: __m128i, b3: __m128i,
) -> (__m128i, __m128i, __m128i, __m128i) {
    unsafe {
        let (lo02, hi02) = (_mm_unpacklo_epi8(b0, b2), _mm_unpackhi_epi8(b0, b2));
        let (lo13, hi13) = (_mm_unpacklo_epi8(b1, b3), _mm_unpackhi_epi8(b1, b3));
        (_mm_unpacklo_epi8(lo02, lo13), _mm_unpackhi_epi8(lo02, lo13),
         _mm_unpacklo_epi8(hi02, hi13), _mm_unpackhi_epi8(hi02, hi13))
    }
}

pub(super) unsafe fn split_f32_sse2(body: &[u8], p: &mut [Vec<u8>; 4], n: usize) -> usize {
    unsafe {
        let mut i = 0usize;
        while i + 16 <= n {
            let bp = body.as_ptr().add(i * 4);
            let rol = |v| unsafe { _mm_or_si128(_mm_slli_epi32::<1>(v), _mm_srli_epi32::<31>(v)) };
            let (b0, b1, b2, b3) = sse2_transpose4x16(
                rol(_mm_loadu_si128(bp as *const __m128i)), rol(_mm_loadu_si128(bp.add(16) as *const __m128i)),
                rol(_mm_loadu_si128(bp.add(32) as *const __m128i)), rol(_mm_loadu_si128(bp.add(48) as *const __m128i)),
            );
            _mm_storeu_si128(p[0].as_mut_ptr().add(i) as *mut __m128i, b3);
            _mm_storeu_si128(p[1].as_mut_ptr().add(i) as *mut __m128i, b2);
            _mm_storeu_si128(p[2].as_mut_ptr().add(i) as *mut __m128i, b1);
            _mm_storeu_si128(p[3].as_mut_ptr().add(i) as *mut __m128i, b0);
            i += 16;
        }
        i
    }
}

pub(super) unsafe fn join_f32_sse2(p: &[Vec<u8>], out: &mut [u8], n: usize) -> usize {
    unsafe {
        let mut i = 0usize;
        while i + 16 <= n {
            let ror = |v| unsafe { _mm_or_si128(_mm_srli_epi32::<1>(v), _mm_slli_epi32::<31>(v)) };
            let (r0, r1, r2, r3) = sse2_untranspose4x16(
                _mm_loadu_si128(p[3].as_ptr().add(i) as *const __m128i), _mm_loadu_si128(p[2].as_ptr().add(i) as *const __m128i),
                _mm_loadu_si128(p[1].as_ptr().add(i) as *const __m128i), _mm_loadu_si128(p[0].as_ptr().add(i) as *const __m128i),
            );
            let op = out.as_mut_ptr().add(i * 4);
            _mm_storeu_si128(op as *mut __m128i, ror(r0));
            _mm_storeu_si128(op.add(16) as *mut __m128i, ror(r1));
            _mm_storeu_si128(op.add(32) as *mut __m128i, ror(r2));
            _mm_storeu_si128(op.add(48) as *mut __m128i, ror(r3));
            i += 16;
        }
        i
    }
}

pub(super) unsafe fn split_s4_sse2(body: &[u8], p: &mut [Vec<u8>; 4], n: usize) -> usize {
    unsafe {
        let mut i = 0usize;
        while i + 16 <= n {
            let bp = body.as_ptr().add(i * 4);
            let (b0, b1, b2, b3) = sse2_transpose4x16(
                _mm_loadu_si128(bp as *const __m128i), _mm_loadu_si128(bp.add(16) as *const __m128i),
                _mm_loadu_si128(bp.add(32) as *const __m128i), _mm_loadu_si128(bp.add(48) as *const __m128i),
            );
            _mm_storeu_si128(p[0].as_mut_ptr().add(i) as *mut __m128i, b0);
            _mm_storeu_si128(p[1].as_mut_ptr().add(i) as *mut __m128i, b1);
            _mm_storeu_si128(p[2].as_mut_ptr().add(i) as *mut __m128i, b2);
            _mm_storeu_si128(p[3].as_mut_ptr().add(i) as *mut __m128i, b3);
            i += 16;
        }
        i
    }
}

pub(super) unsafe fn join_s4_sse2(p: &[Vec<u8>], out: &mut [u8], n: usize) -> usize {
    unsafe {
        let mut i = 0usize;
        while i + 16 <= n {
            let (r0, r1, r2, r3) = sse2_untranspose4x16(
                _mm_loadu_si128(p[0].as_ptr().add(i) as *const __m128i), _mm_loadu_si128(p[1].as_ptr().add(i) as *const __m128i),
                _mm_loadu_si128(p[2].as_ptr().add(i) as *const __m128i), _mm_loadu_si128(p[3].as_ptr().add(i) as *const __m128i),
            );
            let op = out.as_mut_ptr().add(i * 4);
            _mm_storeu_si128(op as *mut __m128i, r0);
            _mm_storeu_si128(op.add(16) as *mut __m128i, r1);
            _mm_storeu_si128(op.add(32) as *mut __m128i, r2);
            _mm_storeu_si128(op.add(48) as *mut __m128i, r3);
            i += 16;
        }
        i
    }
}

