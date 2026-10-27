#[macro_export]
macro_rules! test_simple {
    ($func:ident) => {
        use crate::test_macro::data::simple::*;
        #[test]
        fn nofunc() {
            $func(NOFUNC_PATH, NOFUNC_CONTENTS);
        }

        #[test]
        fn arith() {
            $func(ARITH_PATH, ARITH_CONTENTS);
        }

        #[test]
        fn generics() {
            $func(GENERICS_PATH, GENERICS_CONTENTS);
        }

        #[test]
        fn dims() {
            $func(DIMS_PATH, DIMS_CONTENTS);
        }
    };
}

#[macro_export]
macro_rules! test_lexer {
    ($func:ident) => {
        use crate::test_macro::data::lexer::*;
        #[test]
        fn bad_indent() {
            $func(BAD_INDENT_PATH, BAD_INDENT_CONTENTS);
        }

        #[test]
        fn bad_lits() {
            $func(BAD_LITS_PATH, BAD_LITS_CONTENTS);
        }
    };
}

pub mod data {
    pub mod simple {
        pub const NOFUNC_PATH: &str = "simple/nofunc.rov";
        pub const NOFUNC_CONTENTS: &str = include_str!("../../samples/simple/nofunc.rov");

        pub const ARITH_PATH: &str = "simple/arith.rov";
        pub const ARITH_CONTENTS: &str = include_str!("../../samples/simple/arith.rov");

        pub const GENERICS_PATH: &str = "simple/generics.rov";
        pub const GENERICS_CONTENTS: &str = include_str!("../../samples/simple/generics.rov");

        pub const DIMS_PATH: &str = "simple/dims.rov";
        pub const DIMS_CONTENTS: &str = include_str!("../../samples/simple/dims.rov");
    }
    pub mod lexer {
        pub const BAD_INDENT_PATH: &str = "lexer/bad_indent.rov";
        pub const BAD_INDENT_CONTENTS: &str = include_str!("../../samples/lexer/bad_indent.rov");

        pub const BAD_LITS_PATH: &str = "lexer/bad_lits.rov";
        pub const BAD_LITS_CONTENTS: &str = include_str!("../../samples/lexer/bad_lits.rov");
    }
}
