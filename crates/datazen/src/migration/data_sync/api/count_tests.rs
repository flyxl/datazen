use super::*;

#[test]
fn count_value_as_u64_accepts_int_float_and_numeric_string() {
    assert_eq!(count_value_as_u64(&Value::Integer(12)), Some(12));
    assert_eq!(count_value_as_u64(&Value::Float(7.0)), Some(7));
    assert_eq!(count_value_as_u64(&Value::String("3".into())), Some(3));
    assert_eq!(count_value_as_u64(&Value::Integer(-1)), None);
}
