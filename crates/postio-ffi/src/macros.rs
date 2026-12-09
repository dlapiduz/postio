//! Declarative macros for 1:1 UniFFI mirror types.

macro_rules! ffi_enum {
    (
        $(#[$meta:meta])*
        pub enum $ffi:ident from $src:path {
            $(
                $(#[$vmeta:meta])*
                $variant:ident $(=> $src_variant:ident)?
            ),* $(,)?
        }
        $(else $fallback:ident)?
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
        pub enum $ffi {
            $(
                $(#[$vmeta])*
                $variant,
            )*
        }

        impl From<$src> for $ffi {
            fn from(value: $src) -> Self {
                match value {
                    $(
                        ffi_enum!(@pat $src, $variant $(=> $src_variant)?) => Self::$variant,
                    )*
                    $(
                        _ => Self::$fallback,
                    )?
                }
            }
        }
    };
    (
        $(#[$meta:meta])*
        pub enum $ffi:ident <-> $src:path {
            $(
                $(#[$vmeta:meta])*
                $variant:ident $(=> $src_variant:ident)?
            ),* $(,)?
        }
    ) => {
        ffi_enum! {
            $(#[$meta])*
            pub enum $ffi from $src {
                $(
                    $(#[$vmeta])*
                    $variant $(=> $src_variant)?,
                )*
            }
        }

        impl From<$ffi> for $src {
            fn from(value: $ffi) -> Self {
                match value {
                    $(
                        $ffi::$variant => ffi_enum!(@pat $src, $variant $(=> $src_variant)?),
                    )*
                }
            }
        }
    };
    (@pat $src:path, $variant:ident) => {
        <$src>::$variant
    };
    (@pat $src:path, $variant:ident => $src_variant:ident) => {
        <$src>::$src_variant
    };
}
