pub fn revoke_per_day() -> usize {
    let count = std::env::var("REVOKE_PER_DAY")
        .expect("REVOKE_PER_DAY must be set")
        .parse()
        .expect("invalid REVOKE_PER_DAY");
    assert!(count > 0);
    count
}
