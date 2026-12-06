//! Dense linear algebra on small real matrices, as the subspace methods need it: the eigenvalues and eigenvectors
//! of a symmetric matrix, the eigenvalues of any square matrix (and so the roots of a polynomial), LU solving and
//! inversion, and least squares by Householder QR.
//!
//! Matrices are row-major `&[f64]` of `n × n` (or `rows × cols`): `a[i * n + j]` is row i, column j.
//!
//! The symmetric eigensolver is the Householder tridiagonalization followed by the implicit QL iteration, and the
//! general one a Householder reduction to Hessenberg form, then Francis' double-shift QR, after Parlett-Reinsch
//! balancing. Both follow the EISPACK routines tred2/tql2 and orthes/hqr as JAMA (NIST, public domain) writes them;
//! see Golub & Van Loan, *Matrix Computations*, §8.3 and §7.5.

#![allow(clippy::needless_range_loop)] // index-heavy numerical code, kept close to its published form

use crate::complex::C64;

const EPS: f64 = f64::EPSILON;

/// C += A · B for row-major A (m × k, row stride lda), B (k × n, ldb), C (m × n, ldc): a 4 × 4 tile of C kept in
/// registers while the k products run, so that each loaded value of A and B serves four times.
#[allow(clippy::too_many_arguments)]
fn gemm_acc(
    m: usize,
    n: usize,
    k: usize,
    a: &[f64],
    lda: usize,
    b: &[f64],
    ldb: usize,
    c: &mut [f64],
    ldc: usize,
) {
    let (m4, n4) = (m - m % 4, n - n % 4);
    for i0 in (0..m4).step_by(4) {
        for j0 in (0..n4).step_by(4) {
            let mut acc = [[0.0f64; 4]; 4];
            for p in 0..k {
                let bv = &b[p * ldb + j0..p * ldb + j0 + 4];
                for (r, row) in acc.iter_mut().enumerate() {
                    let ar = a[(i0 + r) * lda + p];
                    for (x, y) in row.iter_mut().zip(bv) {
                        *x += ar * y;
                    }
                }
            }
            for (r, row) in acc.iter().enumerate() {
                for (x, y) in c[(i0 + r) * ldc + j0..(i0 + r) * ldc + j0 + 4]
                    .iter_mut()
                    .zip(row)
                {
                    *x += y;
                }
            }
        }
    }
    // the edges
    for i in 0..m {
        let js = if i < m4 { n4 } else { 0 };
        for j in js..n {
            let mut s = 0.0;
            for p in 0..k {
                s += a[i * lda + p] * b[p * ldb + j];
            }
            c[i * ldc + j] += s;
        }
    }
}

/// Σ aᵢbᵢ with four partial sums: a sum in one chain cannot be vectorized (its order is fixed); four can.
#[inline]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    let (mut s0, mut s1, mut s2, mut s3) = (0.0, 0.0, 0.0, 0.0);
    let (ca, cb) = (a[..n].chunks_exact(4), b[..n].chunks_exact(4));
    let (ra, rb) = (ca.remainder(), cb.remainder());
    for (x, y) in ca.zip(cb) {
        s0 += x[0] * y[0];
        s1 += x[1] * y[1];
        s2 += x[2] * y[2];
        s3 += x[3] * y[3];
    }
    let mut s = (s0 + s1) + (s2 + s3);
    for (x, y) in ra.iter().zip(rb) {
        s += x * y;
    }
    s
}

/// The eigen-decomposition of a symmetric matrix.
#[derive(Clone, Debug)]
pub struct SymEig {
    /// Order of the matrix.
    pub n: usize,
    /// The eigenvalues, in decreasing order.
    pub values: Vec<f64>,
    /// The eigenvectors, as columns (row-major n × n): column k (`vectors[i * n + k]`) goes with `values[k]`,
    /// of unit norm.
    pub vectors: Vec<f64>,
}

impl SymEig {
    /// Component i of eigenvector k.
    pub fn at(&self, i: usize, k: usize) -> f64 {
        self.vectors[i * self.n + k]
    }
    /// Eigenvector k as a vector.
    pub fn column(&self, k: usize) -> Vec<f64> {
        (0..self.n).map(|i| self.at(i, k)).collect()
    }
}

/// Eigenvalues (decreasing) and eigenvectors of the symmetric `n × n` matrix `a` (only its lower triangle is
/// read; the matrix is taken as symmetric).
pub fn sym_eig(a: &[f64], n: usize) -> SymEig {
    assert_eq!(a.len(), n * n, "sym_eig: a must be n × n");
    if n == 0 {
        return SymEig {
            n,
            values: vec![],
            vectors: vec![],
        };
    }
    // the matrix, symmetrized from its lower triangle and scaled by a power of two to unit size (as LAPACK's
    // dsyev: the reflectors' norms and the secular equation square their entries)
    let big = a.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let (s, back) = unit_scale(big);
    let mut full = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..n {
            full[i * n + j] = s * if j <= i { a[i * n + j] } else { a[j * n + i] };
        }
    }
    let (mut d, mut e, betas) = reduce(&mut full, n);
    let vt: Vec<Vec<f64>> = if n <= DC_LEAF {
        // QL rotates pairs of columns of Q: on Qᵀ they are pairs of contiguous rows (vectorized, cache-friendly)
        let qt = form_qt(&full, &betas, n);
        let mut vt: Vec<Vec<f64>> = qt.chunks_exact(n).map(<[f64]>::to_vec).collect();
        tql2(&mut vt, &mut d, &mut e);
        vt
    } else {
        // divide and conquer on T, then back to A's basis: each eigenvector x = Q u, the reflectors applied to u
        let (vals, mut u) = tridiagonal_eig(&d, &e);
        d = vals;
        apply_q(&full, &betas, n, &mut u);
        u.chunks_exact(n).map(<[f64]>::to_vec).collect()
    };
    // decreasing order
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| d[j].total_cmp(&d[i]));
    let values = order.iter().map(|&k| d[k] * back).collect();
    let mut vectors = vec![0.0; n * n];
    for (c, &k) in order.iter().enumerate() {
        for i in 0..n {
            vectors[i * n + c] = vt[k][i];
        }
    }
    SymEig { n, values, vectors }
}

/// Householder reduction of the symmetric `n × n` matrix `a` (row-major; its upper triangle is read; overwritten)
/// to the tridiagonal T = Qᵀ A Q: its diagonal `d`, its subdiagonal in `e` (e\[i\] = T\[i\]\[i−1\], e\[0\] = 0, as
/// tql2 takes it) and Qᵀ (row-major: row j is column j of Q). Golub & Van Loan, algorithm 8.3.1: each step's
/// reflector from the row right of the diagonal, the trailing block updated by a symmetric rank-2 update on its upper
/// triangle only; every loop runs along rows.
pub fn tridiagonalize(a: &mut [f64], n: usize) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let (d, e, betas) = reduce(a, n);
    let qt = form_qt(a, &betas, n);
    (d, e, qt)
}

/// The reduction alone: d, e, and each step's β (its reflector v_k kept in row k of `a`, from column k + 1).
fn reduce(a: &mut [f64], n: usize) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let mut e = vec![0.0; n];
    let mut betas = vec![0.0; n];
    let mut p = vec![0.0; n];
    for k in 0..n.saturating_sub(2) {
        let m0 = k + 1; // the trailing block starts here
        let row = k * n;
        let norm = dot(&a[row + m0..row + n], &a[row + m0..row + n]).sqrt();
        if norm == 0.0 {
            e[m0] = 0.0;
            continue;
        }
        let x0 = a[row + m0];
        let alpha = if x0 > 0.0 { -norm } else { norm };
        e[m0] = alpha;
        a[row + m0] = x0 - alpha; // v, kept in row k
        let vtv = dot(&a[row + m0..row + n], &a[row + m0..row + n]);
        let beta = 2.0 / vtv;
        betas[k] = beta;
        // p = β A22 v, A22 symmetric and kept in its upper triangle: each row gives its dot product (j ≥ i) and its
        // share of the others (j > i), both along the row
        let (head, tail) = a.split_at_mut(m0 * n);
        let v = &head[row + m0..row + n];
        let mm = n - m0;
        p[m0..n].fill(0.0);
        for i in 0..mm {
            let r = &tail[i * n + m0 + i..i * n + n];
            let vi = v[i];
            p[m0 + i] += dot(r, &v[i..]);
            for (x, pj) in r[1..].iter().zip(p[m0 + i + 1..n].iter_mut()) {
                *pj += x * vi;
            }
        }
        for pi in p[m0..n].iter_mut() {
            *pi *= beta;
        }
        // w = p − (β pᵀv / 2) v, kept in p
        let k2 = 0.5 * beta * dot(&p[m0..n], v);
        for (pi, vi) in p[m0..n].iter_mut().zip(v) {
            *pi -= k2 * vi;
        }
        // A22 −= v wᵀ + w vᵀ, upper triangle
        for i in 0..mm {
            let (vi, wi) = (v[i], p[m0 + i]);
            let r = &mut tail[i * n + m0 + i..i * n + n];
            for ((x, vj), wj) in r.iter_mut().zip(&v[i..]).zip(&p[m0 + i..n]) {
                *x -= vi * wj + wi * vj;
            }
        }
    }
    let d: Vec<f64> = (0..n).map(|i| a[i * n + i]).collect();
    if n >= 2 {
        e[n - 1] = a[(n - 2) * n + n - 1]; // the upper triangle is the one kept
    }
    (d, e, betas)
}

/// x ← Q x for each row x of `rows` (r × n, row-major): the reflectors H_{n−3} … H_0 of `reduce` applied in turn
/// (Q = H_0 … H_{n−3}), each as a dot product and an update along the row.
fn apply_q(a: &[f64], betas: &[f64], n: usize, rows: &mut [f64]) {
    for k in (0..n.saturating_sub(2)).rev() {
        let beta = betas[k];
        if beta == 0.0 {
            continue;
        }
        let m0 = k + 1;
        let v = &a[k * n + m0..k * n + n];
        // four rows at a time: v is read once for the four dot products, once for the four updates
        let mut quads = rows.chunks_exact_mut(4 * n);
        for q in quads.by_ref() {
            let (r0, rest) = q.split_at_mut(n);
            let (r1, rest) = rest.split_at_mut(n);
            let (r2, r3) = rest.split_at_mut(n);
            let len = v.len();
            let (x0, x1, x2, x3) = (
                &mut r0[m0..m0 + len],
                &mut r1[m0..m0 + len],
                &mut r2[m0..m0 + len],
                &mut r3[m0..m0 + len],
            );
            let v = &v[..len]; // equal lengths, so the loops below run without bounds checks
            let (mut s0, mut s1, mut s2, mut s3) = (0.0, 0.0, 0.0, 0.0);
            for j in 0..v.len() {
                let vj = v[j];
                s0 += x0[j] * vj;
                s1 += x1[j] * vj;
                s2 += x2[j] * vj;
                s3 += x3[j] * vj;
            }
            let (s0, s1, s2, s3) = (beta * s0, beta * s1, beta * s2, beta * s3);
            for j in 0..v.len() {
                let vj = v[j];
                x0[j] -= s0 * vj;
                x1[j] -= s1 * vj;
                x2[j] -= s2 * vj;
                x3[j] -= s3 * vj;
            }
        }
        for x in quads.into_remainder().chunks_exact_mut(n) {
            let s = beta * dot(&x[m0..], v);
            if s != 0.0 {
                for (p, q) in x[m0..].iter_mut().zip(v) {
                    *p -= s * q;
                }
            }
        }
    }
}

/// Qᵀ (row-major) from the reflectors of `reduce`.
fn form_qt(a: &[f64], betas: &[f64], n: usize) -> Vec<f64> {
    // Q = H_0 … H_{n−3}, built from the identity by applying the last reflector first, each to the rows it touches
    let mut q = vec![0.0; n * n];
    for i in 0..n {
        q[i * n + i] = 1.0;
    }
    let mut w = vec![0.0; n];
    for k in (0..n.saturating_sub(2)).rev() {
        let beta = betas[k];
        if beta == 0.0 {
            continue;
        }
        let m0 = k + 1;
        let v = &a[k * n + m0..k * n + n];
        // Q_sub ← (I − β v vᵀ) Q_sub, Q_sub = rows and columns m0..n: wᵀ = vᵀ Q_sub, then Q_sub −= β v wᵀ
        w[m0..n].fill(0.0);
        for (i, vi) in v.iter().enumerate() {
            let r = &q[(m0 + i) * n + m0..(m0 + i) * n + n];
            for (wj, x) in w[m0..n].iter_mut().zip(r) {
                *wj += vi * x;
            }
        }
        for (i, vi) in v.iter().enumerate() {
            let f = beta * vi;
            let r = &mut q[(m0 + i) * n + m0..(m0 + i) * n + n];
            for (x, wj) in r.iter_mut().zip(&w[m0..n]) {
                *x -= f * wj;
            }
        }
    }
    // transposed: row j of Qᵀ is column j of Q
    for i in 0..n {
        for j in i + 1..n {
            q.swap(i * n + j, j * n + i);
        }
    }
    q
}

// ---- divide and conquer for the symmetric tridiagonal eigenproblem ----
// Cuppen (1981), with Gu & Eisenstat's (1995) eigenvectors, as LAPACK's dstedc / dlaed*: T split in two halves
// coupled by a rank-one term ρvvᵀ, each half solved recursively, then D + ρzzᵀ (D the halves' eigenvalues, z their
// eigenvectors' coupling components) solved by its secular equation. Small z components and close eigenvalues are
// deflated first; each root is found relative to its nearest pole (so d − λ is exact); z is recomputed from the
// roots (Löwner's formula), which keeps the eigenvectors orthogonal. Eigenvectors are rows throughout.

/// Below this size a block is solved by QL.
const DC_LEAF: usize = 24;

/// Eigenvalues (ascending) and eigenvectors (rows, row-major n × n: row k goes with value k) of the symmetric
/// tridiagonal matrix with diagonal `d` and subdiagonal `e` (e\[i\] = T\[i\]\[i−1\]; e\[0\] unused).
pub fn tridiagonal_eig(d: &[f64], e: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let big = d
        .iter()
        .chain(e.iter().skip(1))
        .fold(0.0f64, |m, x| m.max(x.abs()));
    let (s, back) = unit_scale(big);
    if s == 1.0 {
        return divide_and_conquer(d, e);
    }
    let ds: Vec<f64> = d.iter().map(|x| x * s).collect();
    let es: Vec<f64> = e.iter().map(|x| x * s).collect();
    let (mut vals, rows) = divide_and_conquer(&ds, &es);
    vals.iter_mut().for_each(|v| *v *= back);
    (vals, rows)
}

/// A power of two s (and 1/s) bringing `big` into [0.5, 1), so squares and products neither underflow nor
/// overflow; exact, so it changes no digit. (1, 1) for 0, non-finite values or a scale already in range.
fn unit_scale(big: f64) -> (f64, f64) {
    if big == 0.0 || !big.is_finite() || (0.5..1.0).contains(&big) {
        return (1.0, 1.0);
    }
    let k = big.log2().floor() as i32 + 1;
    (2f64.powi(-k), 2f64.powi(k))
}

fn divide_and_conquer(d: &[f64], e: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let n = d.len();
    if n == 0 {
        return (vec![], vec![]);
    }
    if n <= DC_LEAF {
        let mut rows: Vec<Vec<f64>> = (0..n)
            .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
            .collect();
        let (mut dd, mut ee) = (d.to_vec(), e.to_vec());
        ee[0] = 0.0;
        tql2(&mut rows, &mut dd, &mut ee);
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&i, &j| dd[i].total_cmp(&dd[j]));
        let vals = order.iter().map(|&k| dd[k]).collect();
        let mut out = Vec::with_capacity(n * n);
        for &k in &order {
            out.extend_from_slice(&rows[k]);
        }
        return (vals, out);
    }
    let m = n / 2;
    let rho = e[m]; // couples m − 1 and m
    let (mut d1, mut d2) = (d[..m].to_vec(), d[m..].to_vec());
    d1[m - 1] -= rho;
    d2[0] -= rho;
    let (v1, r1) = divide_and_conquer(&d1, &e[..m]);
    let (v2, r2) = divide_and_conquer(&d2, &e[m..]);
    merge(m, &v1, &r1, &v2, &r2, rho)
}

/// The eigen-decomposition of diag(T₁, T₂) + ρvvᵀ (v = e_{m−1} + e_m), from those of T₁ (m × m) and T₂.
fn merge(
    m: usize,
    v1: &[f64],
    r1: &[f64],
    v2: &[f64],
    r2: &[f64],
    rho: f64,
) -> (Vec<f64>, Vec<f64>) {
    let n2 = v2.len();
    let n = m + n2;
    // the basis: T₁'s eigenvectors padded on the right, T₂'s on the left; each row's nonzero span is kept
    let mut basis = vec![0.0; n * n];
    let mut span: Vec<(usize, usize)> = Vec::with_capacity(n);
    for j in 0..m {
        basis[j * n..j * n + m].copy_from_slice(&r1[j * m..(j + 1) * m]);
        span.push((0, m));
    }
    for j in 0..n2 {
        basis[(m + j) * n + m..(m + j + 1) * n].copy_from_slice(&r2[j * n2..(j + 1) * n2]);
        span.push((m, n));
    }
    let mut d: Vec<f64> = v1.iter().chain(v2).copied().collect();
    let mut z: Vec<f64> = (0..m)
        .map(|j| r1[j * m + m - 1])
        .chain((0..n2).map(|j| r2[j * n2]))
        .collect();
    // ρ < 0: the eigenvalues of −(−D + |ρ|zzᵀ)
    let neg = rho < 0.0;
    if neg {
        d.iter_mut().for_each(|x| *x = -*x);
    }
    let znorm = z.iter().map(|x| x * x).sum::<f64>().sqrt();
    let rho = rho.abs() * znorm * znorm; // with z normalized
    if znorm > 0.0 {
        z.iter_mut().for_each(|x| *x /= znorm);
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| d[i].total_cmp(&d[j]));
    let dmax = d.iter().fold(0.0f64, |a, x| a.max(x.abs()));
    let tol = 8.0 * EPS * dmax.max(rho);

    // deflation: a tiny z component, or two close values (a rotation zeroes one z)
    let mut deflated: Vec<usize> = Vec::new();
    let mut kept: Vec<usize> = Vec::new();
    for &j in &order {
        if rho * z[j].abs() <= tol {
            deflated.push(j);
            continue;
        }
        if let Some(&i) = kept.last() {
            let t = z[i].hypot(z[j]);
            let (c, s) = (z[j] / t, -z[i] / t);
            if ((d[j] - d[i]) * c * s).abs() <= tol {
                // rotate i and j: z_i → 0 (deflated), z_j → t
                let (di, dj) = (d[i], d[j]);
                d[i] = c * c * di + s * s * dj;
                d[j] = s * s * di + c * c * dj;
                z[i] = 0.0;
                z[j] = t;
                let (lo, hi) = (span[i].0.min(span[j].0), span[i].1.max(span[j].1));
                for k in lo..hi {
                    let (bi, bj) = (basis[i * n + k], basis[j * n + k]);
                    basis[i * n + k] = c * bi + s * bj;
                    basis[j * n + k] = -s * bi + c * bj;
                }
                span[i] = (lo, hi);
                span[j] = (lo, hi);
                kept.pop();
                deflated.push(i);
            }
        }
        kept.push(j);
    }

    // the secular equation 1 + ρ Σ z_k² / (d_k − λ) = 0 over the kept ones, one root per interval
    let k = kept.len();
    let dk: Vec<f64> = kept.iter().map(|&i| d[i]).collect();
    let zk: Vec<f64> = kept.iter().map(|&i| z[i]).collect();
    let roots: Vec<(usize, f64)> = (0..k).map(|t| secular_root(&dk, &zk, rho, t)).collect();
    let lam = |t: usize| dk[roots[t].0] + roots[t].1;
    // d_i − λ_t, from λ_t's own pole: exact differences of the d's, then the small τ
    let delta = |i: usize, t: usize| (dk[i] - dk[roots[t].0]) - roots[t].1;
    // Löwner: the z for which the computed roots are exact (Gu & Eisenstat)
    let zhat: Vec<f64> = (0..k)
        .map(|i| {
            let mut w = -delta(i, i) / rho;
            for t in 0..k {
                if t != i {
                    w *= -delta(i, t) / (dk[t] - dk[i]);
                }
            }
            w.max(0.0).sqrt().copysign(zk[i])
        })
        .collect();

    // the eigenvectors: kept roots as combinations of the basis rows, deflated ones as their own (rotated) row
    let mut vals = Vec::with_capacity(n);
    let mut rows = vec![0.0; n * n];
    // U (k × k): row t holds root t's vector in the basis, normalized
    let mut uu = vec![0.0; k * k];
    for t in 0..k {
        let ut = &mut uu[t * k..(t + 1) * k];
        for i in 0..k {
            ut[i] = zhat[i] / delta(i, t);
        }
        let norm = dot(ut, ut).sqrt();
        ut.iter_mut().for_each(|x| *x /= norm);
        vals.push(lam(t));
    }
    // rows = U · B (B the kept basis rows), by groups of rows sharing a span (T₁'s, T₂'s, the rotated ones): each
    // group's columns of U and rows of B packed, then one product on its span
    let mut groups: Vec<((usize, usize), Vec<usize>)> = Vec::new();
    for (i, &b) in kept.iter().enumerate() {
        match groups.iter_mut().find(|g| g.0 == span[b]) {
            Some(g) => g.1.push(i),
            None => groups.push((span[b], vec![i])),
        }
    }
    for ((lo, hi), members) in &groups {
        let (g, w) = (members.len(), hi - lo);
        let mut ap = vec![0.0; k * g];
        for t in 0..k {
            for (c, &i) in members.iter().enumerate() {
                ap[t * g + c] = uu[t * k + i];
            }
        }
        let mut bp = vec![0.0; g * w];
        for (c, &i) in members.iter().enumerate() {
            let b = kept[i];
            bp[c * w..(c + 1) * w].copy_from_slice(&basis[b * n + lo..b * n + hi]);
        }
        gemm_acc(k, w, g, &ap, g, &bp, w, &mut rows[*lo..], n);
    }
    for (q, &j) in deflated.iter().enumerate() {
        rows[(k + q) * n..(k + q + 1) * n].copy_from_slice(&basis[j * n..(j + 1) * n]);
        vals.push(d[j]);
    }
    if neg {
        vals.iter_mut().for_each(|x| *x = -*x);
    }
    // ascending
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| vals[a].total_cmp(&vals[b]));
    let sorted_vals = idx.iter().map(|&i| vals[i]).collect();
    let mut sorted_rows = Vec::with_capacity(n * n);
    for &i in &idx {
        sorted_rows.extend_from_slice(&rows[i * n..(i + 1) * n]);
    }
    (sorted_vals, sorted_rows)
}

/// Root t of 1 + ρ Σ z_k² / (d_k − λ) = 0 (d ascending, ρ > 0, Σ z² ≤ 1): the one in (d_t, d_{t+1}), or
/// (d_{k−1}, d_{k−1} + ρ] for the last. Returned as (its nearer pole o, τ): λ = d_o + τ, τ found in the shifted
/// variable (so that d_i − λ = (d_i − d_o) − τ keeps its digits), by Newton's steps kept inside a bracket.
fn secular_root(d: &[f64], z: &[f64], rho: f64, t: usize) -> (usize, f64) {
    let k = d.len();
    // g(τ) = 1 + ρ Σ z_i² / (δ_i − τ), δ_i = d_i − d_o; Newton runs on h = τ·g, which has no pole at τ = 0:
    // h(τ) = τ + ρ τ Σ z_i² / (δ_i − τ) (the term of o is exactly −ρ z_o²), h' = 1 + ρ Σ z_i² δ_i / (δ_i − τ)²;
    // in four partial sums, so that the loop runs on vectors
    let mut delta = vec![0.0; k];
    let h = |delta: &mut Vec<f64>, o: usize, tau: f64| -> (f64, f64) {
        for (x, &di) in delta.iter_mut().zip(d) {
            *x = di - d[o];
        }
        let (mut a, mut b) = ([0.0f64; 4], [0.0f64; 4]);
        let (cd, cz) = (delta.chunks_exact(4), z.chunks_exact(4));
        let (rd, rz) = (cd.remainder(), cz.remainder());
        for (dd, zz) in cd.zip(cz) {
            for l in 0..4 {
                let q = zz[l] / (dd[l] - tau);
                a[l] += zz[l] * q;
                b[l] += q * q * dd[l];
            }
        }
        let (mut sa, mut sb) = ((a[0] + a[1]) + (a[2] + a[3]), (b[0] + b[1]) + (b[2] + b[3]));
        for (&dd, &zz) in rd.iter().zip(rz) {
            let q = zz / (dd - tau);
            sa += zz * q;
            sb += q * q * dd;
        }
        (tau + rho * tau * sa, 1.0 + rho * sb)
    };
    // the pole nearer the root, and the bracket in τ
    let (o, mut lo, mut hi) = if t + 1 < k {
        let half = (d[t + 1] - d[t]) / 2.0;
        // g(half) ≥ 0 ⇔ the root is in the left half; h = τ g with τ = half > 0
        if h(&mut delta, t, half).0 >= 0.0 {
            (t, 0.0, half)
        } else {
            (t + 1, -half, 0.0)
        }
    } else {
        (t, 0.0, rho)
    };
    // h's sign in the bracket: g goes from − to +, τ keeps one sign: h goes − → + (τ > 0) or + → − (τ < 0)
    let up = o == t;
    // a first guess: the two poles around the root kept, the others' sum frozen at the bracket's middle (a
    // quadratic in τ), so that Newton starts close
    let mid = (lo + hi) / 2.0;
    let other = if up { t + 1 } else { t };
    let mut c = 1.0;
    for i in 0..k {
        if i != o && (i != other || t + 1 == k) {
            c += rho * z[i] * z[i] / ((d[i] - d[o]) - mid);
        }
    }
    let ao = rho * z[o] * z[o];
    let mut tau = if t + 1 == k {
        // one pole: c − ao / τ = 0
        if c > 0.0 {
            ao / c
        } else {
            mid
        }
    } else {
        // c + ao / (−τ) + an / (δ − τ) = 0, δ the other pole: c τ² − (c δ + ao + an) τ + ao δ = 0 (times −1 for δ < 0)
        let delta = d[other] - d[o];
        let an = rho * z[other] * z[other];
        let b = c * delta + ao + an;
        let disc = b * b - 4.0 * c * ao * delta;
        if disc >= 0.0 && b != 0.0 {
            // the root between 0 and δ, in its cancellation-free form
            let q = b + b.signum() * disc.sqrt();
            let r1 = 2.0 * ao * delta / q;
            if r1 > lo && r1 < hi {
                r1
            } else if c != 0.0 && (q / (2.0 * c)) > lo && (q / (2.0 * c)) < hi {
                q / (2.0 * c)
            } else {
                mid
            }
        } else {
            mid
        }
    };
    if !(tau > lo && tau < hi) {
        tau = mid;
    }
    for _ in 0..100 {
        let (v, dv) = h(&mut delta, o, tau);
        if v == 0.0 || !v.is_finite() {
            break;
        }
        if (v < 0.0) == up {
            lo = tau;
        } else {
            hi = tau;
        }
        let step = v / dv;
        // converged: Newton's step is down to a few ulps of τ (taking it, or not, changes nothing that matters)
        if step.abs() <= 4.0 * EPS * tau.abs() {
            let next = tau - step;
            if next > lo && next < hi {
                tau = next;
            }
            break;
        }
        let next = tau - step;
        tau = if next > lo && next < hi {
            next
        } else {
            (lo + hi) / 2.0
        };
        if (hi - lo) <= 2.0 * EPS * lo.abs().max(hi.abs()) {
            break;
        }
    }
    (o, tau)
}

// Implicit QL on the tridiagonal (d, e), the rotations accumulated in vt (the transformation transposed: row k is
// column k): d becomes the eigenvalues, row k of vt the eigenvector of d[k].
fn tql2(vt: &mut [Vec<f64>], d: &mut [f64], e: &mut [f64]) {
    let n = d.len();
    for i in 1..n {
        e[i - 1] = e[i];
    }
    e[n - 1] = 0.0;
    let (mut f, mut tst1) = (0.0f64, 0.0f64);
    for l in 0..n {
        tst1 = tst1.max(d[l].abs() + e[l].abs());
        let mut m = l;
        while m < n - 1 && e[m].abs() > EPS * tst1 {
            m += 1;
        }
        if m > l {
            for _ in 0..60 {
                let mut g = d[l];
                let mut p = (d[l + 1] - g) / (2.0 * e[l]);
                let mut r = p.hypot(1.0);
                if p < 0.0 {
                    r = -r;
                }
                d[l] = e[l] / (p + r);
                d[l + 1] = e[l] * (p + r);
                let dl1 = d[l + 1];
                let mut h = g - d[l];
                for di in d.iter_mut().skip(l + 2) {
                    *di -= h;
                }
                f += h;
                p = d[m];
                let (mut c, mut c2, mut c3) = (1.0, 1.0, 1.0);
                let el1 = e[l + 1];
                let (mut s, mut s2) = (0.0, 0.0);
                for i in (l..m).rev() {
                    c3 = c2;
                    c2 = c;
                    s2 = s;
                    g = c * e[i];
                    h = c * p;
                    r = p.hypot(e[i]);
                    e[i + 1] = s * r;
                    s = e[i] / r;
                    c = p / r;
                    p = c * d[i] - s * g;
                    d[i + 1] = h + s * (c * g + s * d[i]);
                    let (lo, hi) = vt.split_at_mut(i + 1);
                    for (a, b) in lo[i].iter_mut().zip(hi[0].iter_mut()) {
                        let h = *b;
                        *b = s * *a + c * h;
                        *a = c * *a - s * h;
                    }
                }
                p = -s * s2 * c3 * el1 * e[l] / dl1;
                e[l] = s * p;
                d[l] = c * p;
                if e[l].abs() <= EPS * tst1 || e[l].is_nan() {
                    break;
                }
            }
        }
        d[l] += f;
        e[l] = 0.0;
    }
}

/// The eigenvalues of the square `n × n` matrix `a` (any, not symmetric), as `numpy.linalg.eigvals`, in no
/// particular order; complex ones come in conjugate pairs. A value that the QR iteration could not isolate (after
/// 30·n iterations) is NaN.
pub fn eigvals(a: &[f64], n: usize) -> Vec<C64> {
    assert_eq!(a.len(), n * n, "eigvals: a must be n × n");
    let mut h: Vec<Vec<f64>> = (0..n).map(|i| a[i * n..(i + 1) * n].to_vec()).collect();
    balance(&mut h);
    hessenberg(&mut h);
    hqr(&mut h)
}

// Parlett-Reinsch balancing: a diagonal similarity (powers of 2, so exact) making rows and columns of similar
// norms, which makes the eigenvalues better conditioned.
fn balance(h: &mut [Vec<f64>]) {
    let n = h.len();
    let radix = 2.0f64;
    let sqrdx = radix * radix;
    for _ in 0..100 {
        let mut done = true;
        for i in 0..n {
            let (mut c, mut r) = (0.0, 0.0);
            for j in 0..n {
                if j != i {
                    c += h[j][i].abs();
                    r += h[i][j].abs();
                }
            }
            if c != 0.0 && r != 0.0 && c.is_finite() && r.is_finite() {
                let s = c + r;
                let mut f = 1.0;
                let mut g = r / radix;
                while c < g {
                    f *= radix;
                    c *= sqrdx;
                }
                g = r * radix;
                while c > g {
                    f /= radix;
                    c /= sqrdx;
                }
                if (c + r) / f < 0.95 * s {
                    done = false;
                    let g = 1.0 / f;
                    for x in h[i].iter_mut() {
                        *x *= g;
                    }
                    for row in h.iter_mut() {
                        row[i] *= f;
                    }
                }
            }
        }
        if done {
            break;
        }
    }
}

// Householder reduction to upper Hessenberg form, in place.
fn hessenberg(h: &mut [Vec<f64>]) {
    let n = h.len();
    if n < 3 {
        return;
    }
    let high = n - 1;
    let mut ort = vec![0.0; n];
    for m in 1..high {
        let scale: f64 = (m..=high).map(|i| h[i][m - 1].abs()).sum();
        if scale == 0.0 {
            continue;
        }
        let mut hh = 0.0;
        for i in (m..=high).rev() {
            ort[i] = h[i][m - 1] / scale;
            hh += ort[i] * ort[i];
        }
        let mut g = hh.sqrt();
        if ort[m] > 0.0 {
            g = -g;
        }
        hh -= ort[m] * g;
        ort[m] -= g;
        for j in m..n {
            let f: f64 = (m..=high).rev().map(|i| ort[i] * h[i][j]).sum::<f64>() / hh;
            for i in m..=high {
                h[i][j] -= f * ort[i];
            }
        }
        for row in h.iter_mut() {
            let f: f64 = (m..=high).rev().map(|j| ort[j] * row[j]).sum::<f64>() / hh;
            for j in m..=high {
                row[j] -= f * ort[j];
            }
        }
        ort[m] *= scale;
        h[m][m - 1] = scale * g;
    }
}

// Francis' double-shift QR on an upper Hessenberg matrix: its eigenvalues.
fn hqr(h: &mut [Vec<f64>]) -> Vec<C64> {
    let nn = h.len();
    let mut out = vec![C64::new(f64::NAN, f64::NAN); nn];
    if nn == 0 {
        return out;
    }
    let mut norm = 0.0;
    for i in 0..nn {
        for j in i.saturating_sub(1)..nn {
            norm += h[i][j].abs();
        }
    }
    if !norm.is_finite() {
        return out;
    }
    let low = 0usize;
    let mut n = nn as isize - 1;
    let (mut exshift, mut iter, mut total) = (0.0, 0, 0usize);
    let (mut p, mut q, mut r, mut s, mut z): (f64, f64, f64, f64, f64);
    let (mut w, mut x, mut y);
    while n >= low as isize {
        let nu = n as usize;
        // a single small subdiagonal element
        let mut l = nu;
        while l > low {
            s = h[l - 1][l - 1].abs() + h[l][l].abs();
            if s == 0.0 {
                s = norm;
            }
            if h[l][l - 1].abs() < EPS * s {
                break;
            }
            l -= 1;
        }
        if l == nu {
            // one root
            out[nu] = C64::new(h[nu][nu] + exshift, 0.0);
            n -= 1;
            iter = 0;
        } else if l + 1 == nu {
            // two roots
            w = h[nu][nu - 1] * h[nu - 1][nu];
            p = (h[nu - 1][nu - 1] - h[nu][nu]) / 2.0;
            q = p * p + w;
            z = q.abs().sqrt();
            x = h[nu][nu] + exshift;
            if q >= 0.0 {
                z = if p >= 0.0 { p + z } else { p - z };
                let a = x + z;
                let b = if z != 0.0 { x - w / z } else { a };
                out[nu - 1] = C64::new(a, 0.0);
                out[nu] = C64::new(b, 0.0);
            } else {
                out[nu - 1] = C64::new(x + p, z);
                out[nu] = C64::new(x + p, -z);
            }
            n -= 2;
            iter = 0;
        } else {
            total += 1;
            if total > 30 * nn.max(10) {
                break; // no convergence: the rest stays NaN
            }
            x = h[nu][nu];
            y = h[nu - 1][nu - 1];
            w = h[nu][nu - 1] * h[nu - 1][nu];
            // exceptional shifts
            if iter == 10 {
                exshift += x;
                for (i, row) in h.iter_mut().enumerate().take(nu + 1).skip(low) {
                    row[i] -= x;
                }
                s = h[nu][nu - 1].abs() + h[nu - 1][nu - 2].abs();
                x = 0.75 * s;
                y = x;
                w = -0.4375 * s * s;
            }
            if iter == 30 {
                s = (y - x) / 2.0;
                s = s * s + w;
                if s > 0.0 {
                    s = s.sqrt();
                    if y < x {
                        s = -s;
                    }
                    s = x - w / ((y - x) / 2.0 + s);
                    for (i, row) in h.iter_mut().enumerate().take(nu + 1).skip(low) {
                        row[i] -= s;
                    }
                    exshift += s;
                    x = 0.964;
                    y = x;
                    w = x;
                }
            }
            iter += 1;
            // two consecutive small subdiagonal elements
            let mut m = nu - 2;
            loop {
                z = h[m][m];
                r = x - z;
                s = y - z;
                p = (r * s - w) / h[m + 1][m] + h[m][m + 1];
                q = h[m + 1][m + 1] - z - r - s;
                r = h[m + 2][m + 1];
                s = p.abs() + q.abs() + r.abs();
                p /= s;
                q /= s;
                r /= s;
                if m == l {
                    break;
                }
                if h[m][m - 1].abs() * (q.abs() + r.abs())
                    < EPS * (p.abs() * (h[m - 1][m - 1].abs() + z.abs() + h[m + 1][m + 1].abs()))
                {
                    break;
                }
                m -= 1;
            }
            for i in m + 2..=nu {
                h[i][i - 2] = 0.0;
                if i > m + 2 {
                    h[i][i - 3] = 0.0;
                }
            }
            // the double QR step on rows l..n and columns m..n
            for k in m..nu {
                let notlast = k != nu - 1;
                if k != m {
                    p = h[k][k - 1];
                    q = h[k + 1][k - 1];
                    r = if notlast { h[k + 2][k - 1] } else { 0.0 };
                    x = p.abs() + q.abs() + r.abs();
                    if x == 0.0 {
                        break;
                    }
                    p /= x;
                    q /= x;
                    r /= x;
                }
                s = (p * p + q * q + r * r).sqrt();
                if p < 0.0 {
                    s = -s;
                }
                if s != 0.0 {
                    if k != m {
                        h[k][k - 1] = -s * x;
                    } else if l != m {
                        h[k][k - 1] = -h[k][k - 1];
                    }
                    p += s;
                    x = p / s;
                    y = q / s;
                    z = r / s;
                    q /= p;
                    r /= p;
                    for j in k..nn {
                        p = h[k][j] + q * h[k + 1][j];
                        if notlast {
                            p += r * h[k + 2][j];
                            h[k + 2][j] -= p * z;
                        }
                        h[k][j] -= p * x;
                        h[k + 1][j] -= p * y;
                    }
                    for row in h.iter_mut().take(nu.min(k + 3) + 1) {
                        p = x * row[k] + y * row[k + 1];
                        if notlast {
                            p += z * row[k + 2];
                            row[k + 2] -= p * r;
                        }
                        row[k] -= p;
                        row[k + 1] -= p * q;
                    }
                }
            }
        }
    }
    out
}

/// The roots of the polynomial `c[0]·zⁿ + c[1]·zⁿ⁻¹ + … + c[n]` (highest power first, as `numpy.roots`): the
/// eigenvalues of its companion matrix. Leading zeros are dropped; trailing zeros give roots at 0.
pub fn roots(c: &[f64]) -> Vec<C64> {
    let Some(first) = c.iter().position(|&v| v != 0.0) else {
        return vec![];
    };
    let last = c.iter().rposition(|&v| v != 0.0).unwrap_or(first);
    let zeros = c.len() - 1 - last; // trailing zeros: roots at 0
    let c = &c[first..=last];
    let n = c.len() - 1;
    let mut out = if n > 0 {
        let mut a = vec![0.0; n * n];
        for j in 0..n {
            a[j] = -c[j + 1] / c[0];
        }
        for i in 1..n {
            a[i * n + i - 1] = 1.0;
        }
        eigvals(&a, n)
    } else {
        vec![]
    };
    out.resize(out.len() + zeros, C64::ZERO);
    out
}

/// LU factorization with partial pivoting of a square matrix, for solving and inverting.
#[derive(Clone, Debug)]
pub struct Lu {
    n: usize,
    lu: Vec<f64>,
    piv: Vec<usize>,
    sign: f64,
}

impl Lu {
    /// Factors the `n × n` matrix `a`. None if it is singular (a zero pivot).
    pub fn new(a: &[f64], n: usize) -> Option<Lu> {
        assert_eq!(a.len(), n * n, "Lu: a must be n × n");
        let mut lu = a.to_vec();
        let mut piv: Vec<usize> = (0..n).collect();
        let mut sign = 1.0;
        for k in 0..n {
            let p = (k..n).max_by(|&i, &j| lu[i * n + k].abs().total_cmp(&lu[j * n + k].abs()))?;
            if lu[p * n + k] == 0.0 || !lu[p * n + k].is_finite() {
                return None;
            }
            if p != k {
                for j in 0..n {
                    lu.swap(p * n + j, k * n + j);
                }
                piv.swap(p, k);
                sign = -sign;
            }
            let d = lu[k * n + k];
            for i in k + 1..n {
                let f = lu[i * n + k] / d;
                lu[i * n + k] = f;
                if f != 0.0 {
                    for j in k + 1..n {
                        lu[i * n + j] -= f * lu[k * n + j];
                    }
                }
            }
        }
        Some(Lu { n, lu, piv, sign })
    }

    /// x such that a·x = b.
    pub fn solve(&self, b: &[f64]) -> Vec<f64> {
        let n = self.n;
        let mut x: Vec<f64> = self.piv.iter().map(|&p| b[p]).collect();
        for i in 0..n {
            for k in 0..i {
                x[i] -= self.lu[i * n + k] * x[k];
            }
        }
        for i in (0..n).rev() {
            for k in i + 1..n {
                x[i] -= self.lu[i * n + k] * x[k];
            }
            x[i] /= self.lu[i * n + i];
        }
        x
    }

    /// The determinant.
    pub fn det(&self) -> f64 {
        (0..self.n)
            .map(|i| self.lu[i * self.n + i])
            .product::<f64>()
            * self.sign
    }

    /// The inverse (row-major n × n).
    pub fn inverse(&self) -> Vec<f64> {
        let n = self.n;
        let mut inv = vec![0.0; n * n];
        let mut e = vec![0.0; n];
        for j in 0..n {
            e.fill(0.0);
            e[j] = 1.0;
            for (i, v) in self.solve(&e).into_iter().enumerate() {
                inv[i * n + j] = v;
            }
        }
        inv
    }
}

/// The inverse of the `n × n` matrix `a`, None if it is singular.
pub fn inverse(a: &[f64], n: usize) -> Option<Vec<f64>> {
    Lu::new(a, n).map(|lu| lu.inverse())
}

/// x minimizing ‖a·x − b‖ for the `rows × cols` matrix `a` (rows ≥ cols, full column rank), by Householder QR.
/// None if a column is (numerically) dependent on the others.
pub fn lstsq(a: &[f64], rows: usize, cols: usize, b: &[f64]) -> Option<Vec<f64>> {
    assert!(
        rows >= cols && a.len() == rows * cols && b.len() == rows,
        "lstsq: shapes"
    );
    let mut q = a.to_vec();
    let mut y = b.to_vec();
    let mut diag = vec![0.0; cols];
    let scale = a
        .iter()
        .fold(0.0f64, |m, v| m.max(v.abs()))
        .max(f64::MIN_POSITIVE);
    for k in 0..cols {
        let nrm = (k..rows)
            .map(|i| q[i * cols + k].powi(2))
            .sum::<f64>()
            .sqrt();
        if nrm <= 1e-13 * scale * (rows as f64).sqrt() {
            return None;
        }
        let alpha = if q[k * cols + k] > 0.0 { -nrm } else { nrm };
        // v = column − alpha·e_k, stored in place
        q[k * cols + k] -= alpha;
        let vnorm2: f64 = (k..rows).map(|i| q[i * cols + k].powi(2)).sum();
        for j in k + 1..cols {
            let dot: f64 = (k..rows).map(|i| q[i * cols + k] * q[i * cols + j]).sum();
            let f = 2.0 * dot / vnorm2;
            for i in k..rows {
                q[i * cols + j] -= f * q[i * cols + k];
            }
        }
        let dot: f64 = (k..rows).map(|i| q[i * cols + k] * y[i]).sum();
        let f = 2.0 * dot / vnorm2;
        for i in k..rows {
            y[i] -= f * q[i * cols + k];
        }
        diag[k] = alpha;
    }
    let mut x = vec![0.0; cols];
    for k in (0..cols).rev() {
        let mut s = y[k];
        for j in k + 1..cols {
            s -= q[k * cols + j] * x[j];
        }
        x[k] = s / diag[k];
    }
    Some(x)
}

/// a·b for `a` of `n × k` and `b` of `k × m` (row-major).
pub fn matmul(a: &[f64], b: &[f64], n: usize, k: usize, m: usize) -> Vec<f64> {
    let mut c = vec![0.0; n * m];
    for i in 0..n {
        for l in 0..k {
            let ail = a[i * k + l];
            if ail != 0.0 {
                for j in 0..m {
                    c[i * m + j] += ail * b[l * m + j];
                }
            }
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> f64 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    }

    #[test]
    fn symmetric_eigenpairs_reconstruct_the_matrix() {
        let mut seed = 7;
        for n in [1, 2, 3, 8, 33] {
            let mut a = vec![0.0; n * n];
            for i in 0..n {
                for j in 0..=i {
                    let v = lcg(&mut seed);
                    a[i * n + j] = v;
                    a[j * n + i] = v;
                }
            }
            let e = sym_eig(&a, n);
            assert!(e.values.windows(2).all(|w| w[0] >= w[1]));
            for k in 0..n {
                let v = e.column(k);
                let av = matmul(&a, &v, n, n, 1);
                for i in 0..n {
                    assert!((av[i] - e.values[k] * v[i]).abs() < 1e-12, "n {n} k {k}");
                }
                let norm: f64 = v.iter().map(|x| x * x).sum();
                assert!((norm - 1.0).abs() < 1e-12);
            }
        }
    }

    /// max |Av − λv| / ‖A‖ and max |VᵀV − I| of a decomposition
    fn check(a: &[f64], n: usize, e: &SymEig) -> (f64, f64) {
        let norm = a.iter().fold(0.0f64, |m, x| m.max(x.abs())).max(1e-300) * n as f64;
        let mut res = 0.0f64;
        for k in 0..n {
            let v = e.column(k);
            let av = matmul(a, &v, n, n, 1);
            for i in 0..n {
                res = res.max((av[i] - e.values[k] * v[i]).abs() / norm);
            }
        }
        let mut orth = 0.0f64;
        for p in 0..n {
            for q in 0..=p {
                let s: f64 = (0..n).map(|i| e.at(i, p) * e.at(i, q)).sum();
                orth = orth.max((s - if p == q { 1.0 } else { 0.0 }).abs());
            }
        }
        (res, orth)
    }

    /// Q diag(λ) Qᵀ for a random orthogonal Q (from the eigenvectors of a random symmetric matrix)
    fn with_spectrum(lam: &[f64], seed: &mut u64) -> Vec<f64> {
        let n = lam.len();
        let mut r = vec![0.0; n * n];
        for i in 0..n {
            for j in 0..=i {
                let v = lcg(seed);
                r[i * n + j] = v;
                r[j * n + i] = v;
            }
        }
        let q = sym_eig(&r, n);
        let mut a = vec![0.0; n * n];
        for i in 0..n {
            for j in 0..n {
                a[i * n + j] = (0..n).map(|k| q.at(i, k) * lam[k] * q.at(j, k)).sum();
            }
        }
        a
    }

    #[test]
    fn divide_and_conquer_on_hard_spectra() {
        let mut seed = 11;
        let mut cases: Vec<(String, Vec<f64>, usize)> = Vec::new();
        // random, across the sizes where the solver changes (QL ≤ 24, then halves of every parity)
        for n in [25, 26, 31, 48, 50, 63, 64, 65, 100, 128, 200] {
            let mut a = vec![0.0; n * n];
            for i in 0..n {
                for j in 0..=i {
                    let v = lcg(&mut seed);
                    a[i * n + j] = v;
                    a[j * n + i] = v;
                }
            }
            cases.push((format!("random {n}"), a, n));
        }
        // clusters (deflation by rotations): three values, each many times
        let lam: Vec<f64> = (0..90).map(|i| [1.0, 2.0, -3.0][i % 3]).collect();
        cases.push(("3 values × 30".into(), with_spectrum(&lam, &mut seed), 90));
        // a covariance's shape: a few large values, the rest a tight cluster just above zero (MUSIC's noise subspace)
        let lam: Vec<f64> = (0..80)
            .map(|i| {
                if i < 6 {
                    10.0 * (i + 1) as f64
                } else {
                    1e-6 * (1.0 + 1e-9 * i as f64)
                }
            })
            .collect();
        cases.push((
            "6 lines + noise cluster".into(),
            with_spectrum(&lam, &mut seed),
            80,
        ));
        // graded: twelve orders of magnitude
        let lam: Vec<f64> = (0..60).map(|i| 10f64.powf(-(i as f64) / 5.0)).collect();
        cases.push((
            "graded 1 … 1e-12".into(),
            with_spectrum(&lam, &mut seed),
            60,
        ));
        // identity, zero, diagonal (no coupling at all), rank one
        let n = 40;
        let id: Vec<f64> = (0..n * n)
            .map(|i| if i % (n + 1) == 0 { 1.0 } else { 0.0 })
            .collect();
        cases.push(("identity 40".into(), id, n));
        cases.push(("zero 40".into(), vec![0.0; n * n], n));
        let dg: Vec<f64> = (0..n * n)
            .map(|i| {
                if i % (n + 1) == 0 {
                    lcg(&mut seed)
                } else {
                    0.0
                }
            })
            .collect();
        cases.push(("diagonal 40".into(), dg, n));
        let z: Vec<f64> = (0..n).map(|_| lcg(&mut seed)).collect();
        let r1: Vec<f64> = (0..n * n).map(|i| z[i / n] * z[i % n]).collect();
        cases.push(("rank one 40".into(), r1, n));
        // Wilkinson's W⁺₅₁ (pairs of eigenvalues agreeing to many digits) and a tridiagonal with negative couplings
        let n = 51;
        let mut w = vec![0.0; n * n];
        for i in 0..n {
            w[i * n + i] = (i as f64 - 25.0).abs();
            if i + 1 < n {
                w[i * n + i + 1] = 1.0;
                w[(i + 1) * n + i] = 1.0;
            }
        }
        cases.push(("Wilkinson W+51".into(), w, n));
        let n = 70;
        let mut t = vec![0.0; n * n];
        for i in 0..n {
            t[i * n + i] = lcg(&mut seed);
            if i + 1 < n {
                let c = -lcg(&mut seed).abs();
                t[i * n + i + 1] = c;
                t[(i + 1) * n + i] = c;
            }
        }
        cases.push(("tridiagonal, negative couplings".into(), t, n));
        // far from unit size: squares of the entries would underflow or overflow without scaling
        for scale in [1e-150, 1e-300, 1e150, 1e300] {
            let n = 90;
            let mut a = vec![0.0; n * n];
            for i in 0..n {
                for j in 0..=i {
                    let v = scale * lcg(&mut seed);
                    a[i * n + j] = v;
                    a[j * n + i] = v;
                }
            }
            cases.push((format!("random 90 × {scale:e}"), a, n));
        }
        for (name, a, n) in &cases {
            let e = sym_eig(a, *n);
            let (res, orth) = check(a, *n, &e);
            assert!(e.values.windows(2).all(|w| w[0] >= w[1]), "{name}: order");
            assert!(
                res < 1e-14 && orth < 1e-13,
                "{name}: residual {res:.1e}, orthogonality {orth:.1e}"
            );
        }
    }

    #[test]
    fn tridiagonalization_is_an_orthogonal_similarity() {
        let mut seed = 9;
        let n = 37;
        let mut a = vec![0.0; n * n];
        for i in 0..n {
            for j in 0..=i {
                let v = lcg(&mut seed);
                a[i * n + j] = v;
                a[j * n + i] = v;
            }
        }
        let (d, e, qt) = tridiagonalize(&mut a.clone(), n);
        // Qᵀ A Q, Q = (Qᵀ)ᵀ
        let q: Vec<f64> = (0..n * n).map(|i| qt[(i % n) * n + i / n]).collect();
        let t = matmul(&matmul(&qt, &a, n, n, n), &q, n, n, n);
        for i in 0..n {
            for j in 0..n {
                let want = if i == j {
                    d[i]
                } else if i == j + 1 {
                    e[i]
                } else if j == i + 1 {
                    e[j]
                } else {
                    0.0
                };
                assert!(
                    (t[i * n + j] - want).abs() < 1e-13,
                    "T[{i}][{j}] = {} vs {want}",
                    t[i * n + j]
                );
            }
        }
    }

    #[test]
    fn divide_and_conquer_agrees_with_ql() {
        let mut seed = 5;
        for n in [30, 77, 160] {
            let d: Vec<f64> = (0..n).map(|_| lcg(&mut seed)).collect();
            let e: Vec<f64> = (0..n).map(|_| lcg(&mut seed)).collect();
            let (vals, _) = tridiagonal_eig(&d, &e);
            let mut rows: Vec<Vec<f64>> = (0..n)
                .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
                .collect();
            let (mut dq, mut eq) = (d.clone(), e.clone());
            eq[0] = 0.0;
            tql2(&mut rows, &mut dq, &mut eq);
            dq.sort_by(f64::total_cmp);
            for (a, b) in vals.iter().zip(&dq) {
                assert!((a - b).abs() < 1e-13, "n {n}: {a} vs {b}");
            }
        }
    }

    #[test]
    fn a_known_spectrum_and_repeated_eigenvalues() {
        // diag(3, 1, 1, −2) rotated is still {3, 1, 1, −2}
        let e = sym_eig(
            &[
                3.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -2.0,
            ],
            4,
        );
        assert_eq!(e.values, vec![3.0, 1.0, 1.0, -2.0]);
        let e = sym_eig(&[2.0, 1.0, 1.0, 2.0], 2);
        assert!((e.values[0] - 3.0).abs() < 1e-15 && (e.values[1] - 1.0).abs() < 1e-15);
    }

    #[test]
    fn eigenvalues_of_a_rotation_and_of_a_random_matrix() {
        // rotation by θ scaled by ρ: ρ e^{±iθ}
        let (rho, th) = (0.9f64, 0.7f64);
        let a = [
            rho * th.cos(),
            -rho * th.sin(),
            rho * th.sin(),
            rho * th.cos(),
        ];
        let mut ev = eigvals(&a, 2);
        ev.sort_by(|a, b| a.im.total_cmp(&b.im));
        assert!(
            (ev[1].re - rho * th.cos()).abs() < 1e-14 && (ev[1].im - rho * th.sin()).abs() < 1e-14
        );
        // a random matrix: the sum and product of its eigenvalues are its trace and determinant
        let mut seed = 3;
        for n in [3, 6, 20, 41] {
            let a: Vec<f64> = (0..n * n).map(|_| lcg(&mut seed)).collect();
            let ev = eigvals(&a, n);
            let tr: f64 = (0..n).map(|i| a[i * n + i]).sum();
            let sum = ev.iter().fold(C64::ZERO, |s, &v| s + v);
            assert!(
                (sum.re - tr).abs() < 1e-10 && sum.im.abs() < 1e-10,
                "n {n}: {sum:?} vs {tr}"
            );
            let prod = ev.iter().fold(C64::new(1.0, 0.0), |p, &v| p * v);
            let det = Lu::new(&a, n).unwrap().det();
            assert!(
                (prod.re - det).abs() < 1e-9 * det.abs().max(1.0)
                    && prod.im.abs() < 1e-9 * det.abs().max(1.0)
            );
        }
    }

    #[test]
    fn polynomial_roots() {
        // (z − 1)(z + 2)(z² + 1)
        let mut r = roots(&[1.0, 1.0, -1.0, 1.0, -2.0]);
        r.sort_by(|a, b| (a.re, a.im).partial_cmp(&(b.re, b.im)).unwrap());
        let want = [
            C64::new(-2.0, 0.0),
            C64::new(0.0, -1.0),
            C64::new(0.0, 1.0),
            C64::new(1.0, 0.0),
        ];
        for (a, b) in r.iter().zip(&want) {
            assert!((*a - *b).abs() < 1e-12, "{a:?} {b:?}");
        }
        // roots on the unit circle, degree 40
        let n = 40;
        let mut c = vec![0.0; n + 1];
        c[0] = 1.0;
        c[n] = -1.0;
        let r = roots(&c);
        assert_eq!(r.len(), n);
        assert!(r.iter().all(|z| (z.abs() - 1.0).abs() < 1e-12));
        // trailing zeros: z²(z − 3)
        let r = roots(&[1.0, -3.0, 0.0, 0.0]);
        assert_eq!(r.len(), 3);
        assert_eq!(r.iter().filter(|z| z.abs() == 0.0).count(), 2);
    }

    #[test]
    fn lu_solve_inverse_and_least_squares() {
        let a = [4.0, 3.0, 6.0, 3.0];
        let x = Lu::new(&a, 2).unwrap().solve(&[10.0, 12.0]);
        assert!((x[0] - 1.0).abs() < 1e-14 && (x[1] - 2.0).abs() < 1e-14);
        let inv = inverse(&a, 2).unwrap();
        let id = matmul(&a, &inv, 2, 2, 2);
        assert!(
            (id[0] - 1.0).abs() < 1e-14
                && id[1].abs() < 1e-14
                && id[2].abs() < 1e-14
                && (id[3] - 1.0).abs() < 1e-14
        );
        assert!(inverse(&[1.0, 2.0, 2.0, 4.0], 2).is_none());
        // a line through noisy-free points: exact
        let rows = 5;
        let a: Vec<f64> = (0..rows).flat_map(|i| [1.0, i as f64]).collect();
        let b: Vec<f64> = (0..rows).map(|i| 2.0 + 0.5 * i as f64).collect();
        let x = lstsq(&a, rows, 2, &b).unwrap();
        assert!((x[0] - 2.0).abs() < 1e-13 && (x[1] - 0.5).abs() < 1e-13);
        assert!(lstsq(&[1.0, 2.0, 2.0, 4.0, 3.0, 6.0], 3, 2, &[1.0, 2.0, 3.0]).is_none());
    }
}
