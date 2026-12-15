//! A float's text in the exact-number languages (Lua's `tostring` and `..`): C's `%.14g`, then `.0`
//! where that text reads as an integer, so a float never prints as an integer.

pub use crate::staged::host_rows::spelling::float_text;

#[cfg(test)]
mod tests {
    use super::float_text;

    #[test]
    fn floats_print_as_lua_prints_them() {
        let cases = [
            (1.0, "1.0"),
            (-0.0, "-0.0"),
            (0.1, "0.1"),
            (2f64.powi(53), "9.007199254741e+15"),
            (1e100, "1e+100"),
            (1e-5, "1e-05"),
            (123456.789, "123456.789"),
            (1e14, "1e+14"),
            (1e13, "10000000000000.0"),
            (3.14159265358979, "3.1415926535898"),
            (f64::INFINITY, "inf"),
        ];
        for (value, text) in cases {
            assert_eq!(float_text(value), text, "{value}");
        }
    }
}
