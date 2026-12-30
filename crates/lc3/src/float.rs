//! OpenDynKVM: the float functions that `core` doesn't have. Each is exact (correctly rounded), as `std`'s are.

pub(crate) trait Float {
    fn sqrt(self) -> f32;
    fn floor(self) -> f32;
    fn trunc(self) -> f32;
}

impl Float for f32 {
    fn sqrt(self) -> f32 {
        libm::sqrtf(self)
    }

    fn floor(self) -> f32 {
        libm::floorf(self)
    }

    fn trunc(self) -> f32 {
        libm::truncf(self)
    }
}
