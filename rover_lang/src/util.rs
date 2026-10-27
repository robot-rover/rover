// Idea:
// IndexVec like structure but it lets you insert enums and gives back an enum of keys.
// The key variants can be used to retreive the enum variants directly.

// pub mod range_serde {
//     use std::{ops, range};
//
//     use serde::{Deserialize, Deserializer, Serialize, Serializer};
//
//     pub fn serialize<S, T>(data: &range::Range<T>, ser: S) -> Result<S::Ok, S::Error>
//     where
//         S: Serializer,
//         T: Serialize + Copy,
//     {
//         ops::Range::from(*data).serialize(ser)
//     }
//
//     pub fn deserialize<'de, D, T>(de: D) -> Result<range::Range<T>, D::Error>
//     where
//         D: Deserializer<'de>,
//         T: Deserialize<'de> + Copy,
//     {
//         ops::Range::deserialize(de).map(|r| r.into())
//     }
// }
