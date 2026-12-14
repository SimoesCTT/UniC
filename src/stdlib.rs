//! The Uni standard library, written in Uni itself.
//!
//! `import "std";` loads this module (module name `std`) without a
//! file on disk. Everything here is built on the primitive builtins
//! (`args`, `read_line`, `read_file`, `write_file`, `substr`,
//! `char_code`, `parse_int`, ...) that every back end implements, so
//! the standard library behaves identically on all seven targets.
//! String helpers operate on bytes (ASCII-oriented), matching
//! `len(string)` being the UTF-8 byte length.

pub const STD_SOURCE: &str = r#"
// Uni standard library. Import with: import "std";

pub enum Option<T> { Some(T), None }
pub enum Result<T, E> { Ok(T), Err(E) }

pub fn unwrap_or<T>(opt: Option<T>, fallback: T) -> T {
    return match opt {
        Option::Some(v) => v,
        Option::None => fallback
    };
}

pub fn is_some<T>(opt: Option<T>) -> bool {
    return match opt {
        Option::Some(v) => true,
        Option::None => false
    };
}

// ---- numbers ----

pub fn abs_int(n: int) -> int {
    if n < 0 { return 0 - n; }
    return n;
}

pub fn abs_float(n: float) -> float {
    if n < 0.0 { return 0.0 - n; }
    return n;
}

pub fn min_int(a: int, b: int) -> int {
    if a < b { return a; }
    return b;
}

pub fn max_int(a: int, b: int) -> int {
    if a > b { return a; }
    return b;
}

pub fn clamp_int(n: int, lo: int, hi: int) -> int {
    return min_int(max_int(n, lo), hi);
}

pub fn min_float(a: float, b: float) -> float {
    if a < b { return a; }
    return b;
}

pub fn max_float(a: float, b: float) -> float {
    if a > b { return a; }
    return b;
}

pub fn clamp_float(n: float, lo: float, hi: float) -> float {
    return min_float(max_float(n, lo), hi);
}

// ---- strings (byte-oriented) ----

pub fn index_of(s: string, needle: string) -> int {
    let n = len(needle);
    if n == 0 { return 0; }
    let mut i = 0;
    while i + n <= len(s) {
        if substr(s, i, n) == needle { return i; }
        i = i + 1;
    }
    return 0 - 1;
}

pub fn contains(s: string, needle: string) -> bool {
    return index_of(s, needle) >= 0;
}

pub fn starts_with(s: string, prefix: string) -> bool {
    if len(prefix) > len(s) { return false; }
    return substr(s, 0, len(prefix)) == prefix;
}

pub fn ends_with(s: string, suffix: string) -> bool {
    if len(suffix) > len(s) { return false; }
    return substr(s, len(s) - len(suffix), len(suffix)) == suffix;
}

pub fn upper(s: string) -> string {
    let mut out = "";
    let mut i = 0;
    while i < len(s) {
        let code = char_code(s, i);
        if code >= 97 && code <= 122 {
            out = out + from_char_code(code - 32);
        } else {
            out = out + char_at(s, i);
        }
        i = i + 1;
    }
    return out;
}

pub fn lower(s: string) -> string {
    let mut out = "";
    let mut i = 0;
    while i < len(s) {
        let code = char_code(s, i);
        if code >= 65 && code <= 90 {
            out = out + from_char_code(code + 32);
        } else {
            out = out + char_at(s, i);
        }
        i = i + 1;
    }
    return out;
}

fn is_space(code: int) -> bool {
    return code == 32 || code == 9 || code == 10 || code == 13;
}

pub fn trim(s: string) -> string {
    let mut start = 0;
    let mut end = len(s);
    while start < end && is_space(char_code(s, start)) {
        start = start + 1;
    }
    while end > start && is_space(char_code(s, end - 1)) {
        end = end - 1;
    }
    return substr(s, start, end - start);
}

pub fn split(s: string, sep: string) -> string[] {
    let mut parts: string[] = [];
    if len(sep) == 0 {
        push(parts, s);
        return parts;
    }
    let mut start = 0;
    let mut i = 0;
    while i + len(sep) <= len(s) {
        if substr(s, i, len(sep)) == sep {
            push(parts, substr(s, start, i - start));
            i = i + len(sep);
            start = i;
        } else {
            i = i + 1;
        }
    }
    push(parts, substr(s, start, len(s) - start));
    return parts;
}

pub fn join(parts: string[], sep: string) -> string {
    let mut out = "";
    let mut i = 0;
    while i < len(parts) {
        if i > 0 { out = out + sep; }
        out = out + parts[i];
        i = i + 1;
    }
    return out;
}

pub fn repeat(s: string, count: int) -> string {
    // Binary (doubling) method: build s, s+s, s+s+s+s, ... and
    // append the chunks for the set bits of count. Every chunk is
    // itself a repetition of s, so appending them in increasing
    // size order still yields exactly s repeated count times.
    // Total copying is linear in the result instead of quadratic.
    let mut out = "";
    let mut chunk = s;
    let mut n = count;
    while n > 0 {
        if n % 2 == 1 {
            out = out + chunk;
        }
        n = n / 2;
        if n > 0 {
            chunk = chunk + chunk;
        }
    }
    return out;
}

pub fn reverse(s: string) -> string {
    let mut out = "";
    let mut i = len(s) - 1;
    while i >= 0 {
        out = out + char_at(s, i);
        i = i - 1;
    }
    return out;
}

pub fn parse_int_or(s: string, fallback: int) -> int {
    let text = trim(s);
    if len(text) == 0 { return fallback; }
    let mut i = 0;
    if char_at(text, 0) == "-" || char_at(text, 0) == "+" {
        i = 1;
        if len(text) == 1 { return fallback; }
    }
    while i < len(text) {
        let code = char_code(text, i);
        if code < 48 || code > 57 { return fallback; }
        i = i + 1;
    }
    return parse_int(text);
}

// ---- arrays ----

pub fn map<T, U>(xs: T[], f: fn(T) -> U) -> U[] {
    let mut out: U[] = [];
    for x in xs {
        push(out, f(x));
    }
    return out;
}

pub fn filter<T>(xs: T[], keep: fn(T) -> bool) -> T[] {
    let mut out: T[] = [];
    for x in xs {
        if keep(x) { push(out, x); }
    }
    return out;
}

pub fn fold<T, U>(xs: T[], init: U, combine: fn(U, T) -> U) -> U {
    let mut acc = init;
    for x in xs {
        acc = combine(acc, x);
    }
    return acc;
}

pub fn sum_ints(xs: int[]) -> int {
    let mut total = 0;
    for x in xs {
        total = total + x;
    }
    return total;
}

pub fn contains_int(xs: int[], needle: int) -> bool {
    for x in xs {
        if x == needle { return true; }
    }
    return false;
}

pub fn sort_ints(xs: int[]) {
    let n = len(xs);
    let mut i = 0;
    while i < n {
        let mut j = 0;
        while j + 1 < n - i {
            if xs[j] > xs[j + 1] {
                let tmp = xs[j];
                xs[j] = xs[j + 1];
                xs[j + 1] = tmp;
            }
            j = j + 1;
        }
        i = i + 1;
    }
}
"#;
