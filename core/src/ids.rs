// Derived from Trellis by DanFessler (github.com/DanFessler/trellis @55bb3f2b),
// LicenseRef-Danfessler-NonCommercial-1.0. Private, non-commercial use only.

use std::cell::Cell;
use std::time::{SystemTime, UNIX_EPOCH};

thread_local! {
    static COUNTER: Cell<u64> = const { Cell::new(0) };
    static SEED: Cell<u64> = Cell::new(
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1,
    );
}

/// Short unique ids for panels and splits, e.g. `split-k3j9a1`.
pub fn uid(prefix: &str) -> String {
    let n = COUNTER.with(|c| {
        let n = (c.get() + 1) % 1_000_000;
        c.set(n);
        n
    });
    let random = SEED.with(|s| {
        // xorshift64
        let mut x = s.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.set(x);
        x
    });
    format!("{prefix}-{}{}", base36(random % 36u64.pow(5)), base36(n))
}

fn base36(mut n: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_are_unique_and_prefixed() {
        let a = super::uid("split");
        let b = super::uid("split");
        assert!(a.starts_with("split-"));
        assert_ne!(a, b);
    }
}
