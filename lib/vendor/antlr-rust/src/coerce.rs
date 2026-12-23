//! Unsizing coercion usable from generic code on stable Rust
use std::rc::Rc;

/// Converts a pointer to `T` into a pointer to `Self`.
///
/// Usually `Self` is a trait object type and `T` is a type that implements that trait.
/// Implement it with the [`coerce_from!`](crate::coerce_from) macro.
pub trait CoerceFrom<T: ?Sized> {
    /// Converts `Rc<T>` into `Rc<Self>`
    fn coerce_rc(from: Rc<T>) -> Rc<Self>;
    /// Converts `Box<T>` into `Box<Self>`
    fn coerce_box(from: Box<T>) -> Box<Self>;
    /// Converts `&T` into `&Self`
    fn coerce_ref(from: &T) -> &Self;
    /// Converts `&mut T` into `&mut Self`
    fn coerce_mut(from: &mut T) -> &mut Self;
}

/// Implements [`CoerceFrom<T>`](crate::CoerceFrom) for `dyn Trait<'input> + 'a`
/// for every sized `T: Trait<'input> + 'a`.
///
/// Usage: `antlr_rust::coerce_from!{ 'input : MyTrait<'input> }`
#[macro_export]
macro_rules! coerce_from {
    ($lt:lifetime : $p:path) => {
        impl<$lt, 'coerce_a, CoerceT> $crate::CoerceFrom<CoerceT> for dyn $p + 'coerce_a
        where
            CoerceT: $p + 'coerce_a,
        {
            fn coerce_rc(from: ::std::rc::Rc<CoerceT>) -> ::std::rc::Rc<Self> { from }
            fn coerce_box(from: ::std::boxed::Box<CoerceT>) -> ::std::boxed::Box<Self> { from }
            fn coerce_ref(from: &CoerceT) -> &Self { from }
            fn coerce_mut(from: &mut CoerceT) -> &mut Self { from }
        }
    };
}
