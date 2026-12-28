//! The primitives that typed scans compare.

use memforge_core::Value;

/// A fixed-width primitive the scanner can compare.
pub(crate) trait Scalar: Copy + PartialOrd + Send + Sync + 'static {
    const WIDTH: usize;
    const ZERO: Self;

    fn load(data: &[u8]) -> Option<Self>;

    fn from_value(value: &Value) -> Option<Self>;

    /// The sum, or `None` if the type cannot hold it.
    fn plus(self, other: Self) -> Option<Self>;

    /// The difference, or `None` if the type cannot hold it.
    fn minus(self, other: Self) -> Option<Self>;

    /// Whether the two are at most `tolerance` apart, which is not negative.
    fn is_near(self, other: Self, tolerance: Self) -> bool;
}

macro_rules! common {
    ($ty:ty, $variant:ident) => {
        const WIDTH: usize = size_of::<$ty>();
        const ZERO: Self = 0 as $ty;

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
    };
}

macro_rules! impl_integer {
    ($($ty:ty, $unsigned:ty => $variant:ident);* $(;)?) => {$(
        impl Scalar for $ty {
            common!($ty, $variant);

            #[inline]
            fn plus(self, other: Self) -> Option<Self> {
                self.checked_add(other)
            }

            #[inline]
            fn minus(self, other: Self) -> Option<Self> {
                self.checked_sub(other)
            }

            #[inline]
            fn is_near(self, other: Self, tolerance: Self) -> bool {
                self.abs_diff(other) <= tolerance as $unsigned
            }
        }
    )*};
}

macro_rules! impl_float {
    ($($ty:ty => $variant:ident);* $(;)?) => {$(
        impl Scalar for $ty {
            common!($ty, $variant);

            #[inline]
            fn plus(self, other: Self) -> Option<Self> {
                Some(self + other)
            }

            #[inline]
            fn minus(self, other: Self) -> Option<Self> {
                Some(self - other)
            }

            #[inline]
            fn is_near(self, other: Self, tolerance: Self) -> bool {
                // The difference of two infinities is not a number.
                self == other || (self - other).abs() <= tolerance
            }
        }
    )*};
}

impl_integer! {
    i8, u8 => I8; u8, u8 => U8; i16, u16 => I16; u16, u16 => U16;
    i32, u32 => I32; u32, u32 => U32; i64, u64 => I64; u64, u64 => U64;
}

impl_float! {
    f32 => F32; f64 => F64;
}
