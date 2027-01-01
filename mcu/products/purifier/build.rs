//! Filter the catalogue before parsing firmware modules.
mod selection;
fn main() {
    selection::select();
}
