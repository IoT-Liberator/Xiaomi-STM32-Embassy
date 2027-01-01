// All assemblies start with one named board or several revisions of a shared
// schematic. The family adapter checks the component vocabulary and supplies
// the typed wiring needed by that application.
#[allow(unused_macros)]
macro_rules! board {
    ($(#[$doc:meta])* pub const $symbol:ident; $($declaration:tt)+) => {
        connect! { $(#[$doc])* pub const $symbol; $($declaration)+ }
    };
    (revisions $revisions:tt $($declaration:tt)+) => {
        connect! { revisions $revisions $($declaration)+ }
    };
}
