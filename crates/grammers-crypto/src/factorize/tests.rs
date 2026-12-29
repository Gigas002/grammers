use super::*;

#[test]
fn test_factorization_1() {
    let pq = factorize(1470626929934143021);
    assert_eq!(pq, Some((1206429347, 1218991343)));
}

#[test]
fn test_factorization_2() {
    let pq = factorize(2363612107535801713);
    assert_eq!(pq, Some((1518968219, 1556064227)));
}

#[test]
fn test_factorization_3() {
    let pq = factorize(2804275833720261793);
    assert_eq!(pq, Some((1555252417, 1803100129)));
}

// `pq` comes from an unauthenticated reply, and a number without two prime factors made this
// function panic (such as 15 or 101) or never return (such as 1, 9 or a large prime).
#[test]
fn factorize_finishes_with_any_number() {
    for prime_or_less in [
        0,
        1,
        2,
        3,
        37,
        41,
        101,
        103,
        1669,
        4294967291,
        18446744073709551557,
    ] {
        assert_eq!(factorize(prime_or_less), None, "{prime_or_less}");
    }
    for (pq, factors) in [
        (4, (2, 2)),
        (9, (3, 3)),
        (15, (3, 5)),
        (41 * 41, (41, 41)),
        (101 * 103, (101, 103)),
        (4294967291 * 4294967291, (4294967291, 4294967291)),
        (4294967279 * 4294967291, (4294967279, 4294967291)),
    ] {
        assert_eq!(factorize(pq), Some(factors), "{pq}");
    }
}

#[test]
fn factorize_agrees_with_division_for_small_numbers() {
    for pq in 0..20_000u64 {
        let composite = (2..).take_while(|d| d * d <= pq).any(|d| pq % d == 0);
        match factorize(pq) {
            Some((p, q)) => assert!(composite && 1 < p && p <= q && p * q == pq, "{pq}"),
            None => assert!(!composite, "{pq}"),
        }
    }
}
