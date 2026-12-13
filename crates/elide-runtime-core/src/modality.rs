//! [`each_modality!`]: one walk over every modality the runtime handles.
//!
//! [`each_modality!`]: crate::each_modality!

/// Run `$body` once per modality the runtime handles, binding `$m` to the
/// modality type.
///
/// A report keeps entities per modality and hands them back only through typed
/// accessors, so a walk over "every entity" is one probe per modality. Every
/// such walk goes through this, so adding a modality means adding it here:
///
/// ```
/// use elide::modality::Modality;
///
/// let mut names = Vec::new();
/// elide_runtime_core::each_modality!(|M| names.push(<M as Modality>::NAME));
/// assert_eq!(names, ["text", "tabular", "image", "audio", "metadata"]);
/// ```
#[macro_export]
macro_rules! each_modality {
    (|$m:ident| $body:expr) => {{
        {
            type $m = $crate::__elide::modality::text::Text;
            $body
        }
        {
            type $m = $crate::__elide::modality::tabular::Tabular;
            $body
        }
        {
            type $m = $crate::__elide::modality::image::Image;
            $body
        }
        {
            type $m = $crate::__elide::modality::audio::Audio;
            $body
        }
        {
            type $m = $crate::__elide::modality::metadata::Metadata;
            $body
        }
    }};
}
