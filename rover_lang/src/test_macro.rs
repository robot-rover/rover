
#[macro_export]
macro_rules! test_foreach {
  ($func:tt, $mod:ident) => {


    #[rustfmt::skip]
    mod $mod {
      use super::$func;

      use crate::test_macro::data::*;

      #[test]
      fn test_dims() {
        $func(DIMS_PATH, DIMS_CONTENTS);
      }


      #[rustfmt::skip]
      mod simple {
        use super::$func;

        use crate::test_macro::data::simple::*;

        #[test]
        fn test_nofunc() {
          $func(NOFUNC_PATH, NOFUNC_CONTENTS);
        }


        #[test]
        fn test_arith() {
          $func(ARITH_PATH, ARITH_CONTENTS);
        }


        #[test]
        fn test_generics() {
          $func(GENERICS_PATH, GENERICS_CONTENTS);
        }

      }
    }

  };
}
#[rustfmt::skip]

pub mod data {

  pub const DIMS_PATH: &str = "dims.rov";
  pub const DIMS_CONTENTS: &str = include_str!("../../samples/dims.rov");

  pub mod simple {

    pub const NOFUNC_PATH: &str = "simple/nofunc.rov";
    pub const NOFUNC_CONTENTS: &str = include_str!("../../samples/simple/nofunc.rov");


    pub const ARITH_PATH: &str = "simple/arith.rov";
    pub const ARITH_CONTENTS: &str = include_str!("../../samples/simple/arith.rov");


    pub const GENERICS_PATH: &str = "simple/generics.rov";
    pub const GENERICS_CONTENTS: &str = include_str!("../../samples/simple/generics.rov");

  }
}