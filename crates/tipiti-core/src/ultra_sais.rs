// Pure-Rust O(n) SA-IS suffix array and exact sentinel-indexed BWT.
pub(crate) fn sais(s: &[u32], k: usize) -> Vec<u32> {
    let n = s.len();
    if n <= 1 { return vec![0u32; n]; }
    if n == 2 { return if s[0] < s[1] { vec![0, 1] } else { vec![1, 0] }; }
    let mut is_s = vec![false; n];
    is_s[n - 1] = true;
    for i in (0..n - 1).rev() {
        is_s[i] = if s[i] == s[i + 1] { is_s[i + 1] } else { s[i] < s[i + 1] };
    }
    let is_lms = |i: usize| i > 0 && is_s[i] && !is_s[i - 1];

    let mut counts = vec![0usize; k];
    for &c in s { counts[c as usize] += 1; }
    let mut heads = vec![0usize; k];
    let mut tails = vec![0usize; k];
    let mut sum = 0usize;
    for c in 0..k {
        heads[c] = sum;
        sum += counts[c];
        tails[c] = sum;
    }

    let induce = |sa: &mut [u32], h0: &[usize], t0: &[usize]| {
        let mut h = h0.to_vec();
        let mut t = t0.to_vec();
        for i in 0..n {
            let p = sa[i];
            if p != u32::MAX && p > 0 {
                let prev = (p - 1) as usize;
                if !is_s[prev] {
                    let c = s[prev] as usize;
                    sa[h[c]] = prev as u32;
                    h[c] += 1;
                }
            }
        }
        for i in (0..n).rev() {
            let p = sa[i];
            if p != u32::MAX && p > 0 {
                let prev = (p - 1) as usize;
                if is_s[prev] {
                    let c = s[prev] as usize;
                    t[c] -= 1;
                    sa[t[c]] = prev as u32;
                }
            }
        }
    };

    let mut sa = vec![u32::MAX; n];
    let mut t = tails.clone();
    let mut lms_pos = Vec::new();
    for (i, &ch) in s.iter().enumerate().take(n).skip(1) {
        if is_lms(i) {
            lms_pos.push(i as u32);
            let c = ch as usize;
            t[c] -= 1;
            sa[t[c]] = i as u32;
        }
    }
    induce(&mut sa, &heads, &tails);

    let m = lms_pos.len();
    let mut sorted_lms = Vec::with_capacity(m);
    for &p in &sa {
        if p != u32::MAX && is_lms(p as usize) {
            sorted_lms.push(p);
        }
    }

    let mut name_map = vec![u32::MAX; n];
    let mut cur_name = 0u32;
    if m > 0 {
        name_map[sorted_lms[0] as usize] = 0;
    }
    for idx in 1..m {
        let prev = sorted_lms[idx - 1] as usize;
        let curr = sorted_lms[idx] as usize;
        let mut diff = false;
        let mut d = 0usize;
        loop {
            if s[prev + d] != s[curr + d] || is_s[prev + d] != is_s[curr + d] {
                diff = true;
                break;
            }
            if d > 0 && (is_lms(prev + d) || is_lms(curr + d)) {
                break;
            }
            d += 1;
        }
        if diff { cur_name += 1; }
        name_map[curr] = cur_name;
    }

    let mut s1 = Vec::with_capacity(m);
    for &p in &lms_pos {
        s1.push(name_map[p as usize]);
    }

    let sa1 = if (cur_name as usize) + 1 == m {
        let mut inv = vec![0u32; m];
        for (i, &nm) in s1.iter().enumerate() { inv[nm as usize] = i as u32; }
        inv
    } else {
        sais(&s1, (cur_name as usize) + 1)
    };

    sa.fill(u32::MAX);
    let mut t = tails.clone();
    for i in (0..m).rev() {
        let p = lms_pos[sa1[i] as usize];
        let c = s[p as usize] as usize;
        t[c] -= 1;
        sa[t[c]] = p;
    }
    induce(&mut sa, &heads, &tails);
    sa
}

pub(crate) fn bwt_forward_exact(data: &[u8]) -> (u32, Vec<u8>) {
    let n = data.len();
    if n == 0 { return (0, Vec::new()); }
    let mut s = Vec::with_capacity(n + 1);
    for &b in data { s.push(u32::from(b) + 1); }
    s.push(0);
    let sa = sais(&s, 257);
    let mut out = Vec::with_capacity(n + 1);
    let mut sentinel_row = 0u32;
    for (row, &p) in sa.iter().enumerate() {
        if p == 0 {
            sentinel_row = row as u32;
            out.push(0);
        } else {
            out.push(data[(p - 1) as usize]);
        }
    }
    let mut l_bytes = Vec::with_capacity(n);
    l_bytes.extend_from_slice(&out[..sentinel_row as usize]);
    l_bytes.extend_from_slice(&out[(sentinel_row as usize) + 1..]);
    (sentinel_row, l_bytes)
}

pub(crate) fn bwt_inverse_exact(sentinel_row: u32, lcol: &[u8]) -> Result<Vec<u8>, String> {
    let n = lcol.len();
    if n == 0 { return Ok(Vec::new()); }
    let srow = sentinel_row as usize;
    if srow == 0 || srow > n { return Err("bwt sentinel_row out of bounds".into()); }
    let mut counts = [0u32; 256];
    for &b in lcol { counts[b as usize] += 1; }
    let mut base = [0u32; 256];
    let mut sum = 1u32;
    for c in 0..256 {
        base[c] = sum;
        sum += counts[c];
    }
    let mut lf = vec![0u32; n + 1];
    for r in 0..=n {
        if r == srow {
            lf[r] = 0;
        } else {
            let b = if r < srow { lcol[r] } else { lcol[r - 1] };
            lf[r] = base[b as usize];
            base[b as usize] += 1;
        }
    }
    let mut out = vec![0u8; n];
    let mut cur = 0usize;
    for i in (0..n).rev() {
        let b = if cur < srow { lcol[cur] } else { lcol[cur - 1] };
        out[i] = b;
        cur = *lf.get(cur).ok_or("bwt lf index out of bounds")? as usize;
    }
    Ok(out)
}

