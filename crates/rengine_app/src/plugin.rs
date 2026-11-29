use crate::App;

/// A unit of engine or game functionality installed into `App`.
///
/// Build runs at install time, so a plugin can register systems in a strict
/// order — the same mental model as importing a package in Unity.
pub trait Plugin {
    fn name(&self) -> &'static str;
    fn build(&self, app: &mut App);
}
