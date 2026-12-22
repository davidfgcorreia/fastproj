const UNIT_CENTS: u64 = 1_000;
const BULK_QUANTITY: u32 = 10;

/// Orders of ten or more units get 10% off.
pub fn total_cents(quantity: u32) -> u64 {
    let full = u64::from(quantity) * UNIT_CENTS;
    if quantity >= BULK_QUANTITY {
        full * 9 / 10
    } else {
        full
    }
}

#[cfg(test)]
mod tests {
    use super::total_cents;

    #[test]
    fn discount_starts_at_ten_units() {
        assert_eq!(total_cents(9), 9_000);
        assert_eq!(total_cents(10), 9_000);
        assert_eq!(total_cents(20), 18_000);
    }
}
