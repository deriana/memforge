//! The primitives that typed scans compare.

use memforge_core::Value;

/// A fixed-width primitive the scanner can compare.
pub(crate) trait Scalar: Copy + PartialOrd + Send + Sync + 'static {
    const WIDTH: usize;

    fn load(data: &[u8]) -> Option<Self>;

    fn from_value(value: &Value) -> Option<Self>;
}

macro_rules! impl_scalar {
    ($($ty:ty => $variant:ident),* $(,)?) => {$(
        impl Scalar for $ty {
            const WIDTH: usize = size_of::<$ty>();

            #[inline]
            fn load(data: &[u8]) -> Option<Self> {
                data.first_chunk().copied().map(<$ty>::from_ne_bytes)
            }

            fn from_value(value: &Value) -> Option<Self> {
                match value {
                    Value::$variant(value) => Some(*value),
                    _ => None,
                }
            }
        }
    )*};
}

impl_scalar! {
    i8 => I8, u8 => U8, i16 => I16, u16 => U16, i32 => I32, u32 => U32,
    i64 => I64, u64 => U64, f32 => F32, f64 => F64,
}
