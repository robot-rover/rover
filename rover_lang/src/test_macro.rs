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
        fn mat_mult() {
            $func(MAT_MULT_PATH, MAT_MULT_CONTENTS);
        }

        #[test]
        fn mult() {
            $func(MULT_PATH, MULT_CONTENTS);
        }

        #[test]
        fn dims() {
            $func(DIMS_PATH, DIMS_CONTENTS);
        }

        #[test]
        fn out_dims() {
            $func(OUT_DIMS_PATH, OUT_DIMS_CONTENTS);
        }
    };
}

#[macro_export]
macro_rules! test_lexer {
    ($func:ident) => {
        use crate::test_macro::data::lexer::*;
        #[test]
        fn bad_lits() {
            $func(BAD_LITS_PATH, BAD_LITS_CONTENTS);
        }

        #[test]
        fn unrecognized() {
            $func(UNRECOGNIZED_PATH, UNRECOGNIZED_CONTENTS);
        }

        #[test]
        fn bad_indent() {
            $func(BAD_INDENT_PATH, BAD_INDENT_CONTENTS);
        }
    };
}

#[macro_export]
macro_rules! test_parser {
    ($func:ident) => {
        use crate::test_macro::data::parser::*;
        #[test]
        fn end_early() {
            $func(END_EARLY_PATH, END_EARLY_CONTENTS);
        }

        #[test]
        fn unexpected() {
            $func(UNEXPECTED_PATH, UNEXPECTED_CONTENTS);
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

        pub const MAT_MULT_PATH: &str = "simple/mat_mult.rov";
        pub const MAT_MULT_CONTENTS: &str = include_str!("../../samples/simple/mat_mult.rov");

        pub const MULT_PATH: &str = "simple/mult.rov";
        pub const MULT_CONTENTS: &str = include_str!("../../samples/simple/mult.rov");

        pub const DIMS_PATH: &str = "simple/dims.rov";
        pub const DIMS_CONTENTS: &str = include_str!("../../samples/simple/dims.rov");

        pub const OUT_DIMS_PATH: &str = "simple/out_dims.rov";
        pub const OUT_DIMS_CONTENTS: &str = include_str!("../../samples/simple/out_dims.rov");
    }
    pub mod lexer {
        pub const BAD_LITS_PATH: &str = "lexer/bad_lits.rov";
        pub const BAD_LITS_CONTENTS: &str = include_str!("../../samples/lexer/bad_lits.rov");

        pub const UNRECOGNIZED_PATH: &str = "lexer/unrecognized.rov";
        pub const UNRECOGNIZED_CONTENTS: &str =
            include_str!("../../samples/lexer/unrecognized.rov");

        pub const BAD_INDENT_PATH: &str = "lexer/bad_indent.rov";
        pub const BAD_INDENT_CONTENTS: &str = include_str!("../../samples/lexer/bad_indent.rov");
    }
    pub mod parser {
        pub const END_EARLY_PATH: &str = "parser/end_early.rov";
        pub const END_EARLY_CONTENTS: &str = include_str!("../../samples/parser/end_early.rov");

        pub const UNEXPECTED_PATH: &str = "parser/unexpected.rov";
        pub const UNEXPECTED_CONTENTS: &str = include_str!("../../samples/parser/unexpected.rov");
    }
}
