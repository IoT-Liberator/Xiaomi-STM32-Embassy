//! One physical registry generates module selection, board exports and
//! the typed pin-map selector. Products only refer to the exported board.

macro_rules! assemblies {
    (
        hal { $($file:ident: $board:ident => $name:ident $feature:literal,)* }
        registers { $($shared:ident: { $($pcb:ident $wiring:literal),+ },)* }
    ) => {
        $(
            #[cfg(any(full_catalogue, feature = $feature))]
            mod $file;
            #[cfg(any(full_catalogue, feature = $feature))]
            pub use $file::$board;
        )*
        $(
            #[cfg(any(full_catalogue, $(feature = $wiring),+))]
            mod $shared;
            $(
                #[cfg(any(full_catalogue, feature = $wiring))]
                pub use $shared::$pcb;
            )+
        )*

        /// Physical wiring supported by the typed HAL.
        #[cfg_attr(all(not(full_catalogue), not(any($(feature = $feature),*))), non_exhaustive)]
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Hardware {
            $(#[cfg(any(full_catalogue, feature = $feature))] #[doc = $feature] $name,)*
        }

        impl Hardware {
            $(#[cfg(any(full_catalogue, feature = $feature))]
              pub(crate) const $board: Self = Self::$name;)*

            /// Components of the physical assembly.
            pub const fn board(self) -> &'static Board {
                match self {
                    $(#[cfg(any(full_catalogue, feature = $feature))] Self::$name => &$board,)*
                }
            }
        }
    };
}
