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

macro_rules! ffi_record {
    (
        $(#[$meta:meta])*
        pub struct $ffi:ident from ($var:ident : $src:ty) {
            $(
                $(#[$fmeta:meta])*
                pub $field:ident : $ty:ty $(=> $conv:ident)? $(= $expr:expr)?
            ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
        pub struct $ffi {
            $(
                $(#[$fmeta])*
                pub $field: $ty,
            )*
        }

        impl From<$src> for $ffi {
            fn from($var: $src) -> Self {
                Self {
                    $(
                        $field: ffi_record!(@field $var, $field $(=> $conv)? $(= $expr)?),
                    )*
                }
            }
        }
    };
    (
        $(#[$meta:meta])*
        pub struct $ffi:ident from $src:ty {
            $(
                $(#[$fmeta:meta])*
                pub $field:ident : $ty:ty $(=> $conv:ident)?
            ),* $(,)?
        }
    ) => {
        ffi_record! {
            $(#[$meta])*
            pub struct $ffi from (__value: $src) {
                $(
                    $(#[$fmeta])*
                    pub $field: $ty $(=> $conv)?,
                )*
            }
        }
    };
    (@field $var:ident, $field:ident) => {
        $var.$field
    };
    (@field $var:ident, $field:ident => into) => {
        $var.$field.into()
    };
    (@field $var:ident, $field:ident => vec) => {
        $var.$field.into_iter().map(Into::into).collect()
    };
    (@field $var:ident, $field:ident => opt) => {
        $var.$field.map(Into::into)
    };
    (@field $var:ident, $field:ident => id) => {
        $var.$field.get()
    };
    (@field $var:ident, $field:ident => opt_id) => {
        $var.$field.map(|id| id.get())
    };
    (@field $var:ident, $field:ident => string) => {
        $var.$field.to_string()
    };
    (@field $var:ident, $field:ident => as_u32) => {
        $var.$field as u32
    };
    (@field $var:ident, $field:ident => clone) => {
        $var.$field.clone()
    };
    (@field $var:ident, $field:ident => vec_ref) => {
        $var.$field.iter().map(Into::into).collect()
    };
    (@field $var:ident, $field:ident => opt_ref) => {
        $var.$field.as_ref().map(Into::into)
    };
    (@field $var:ident, $field:ident = $expr:expr) => {
        $expr
    };
}
