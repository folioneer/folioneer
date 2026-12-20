/// A date of a test, written `YYYY-MM-DD`.
pub fn day(text: &str) -> jiff::civil::Date {
    text.parse().expect("a date written YYYY-MM-DD")
}
