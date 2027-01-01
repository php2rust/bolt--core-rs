//! Port of `src/Twig.php`: the names of the functions and filters. The build
//! script has this module too, because the compiler of the templates must know
//! them. What they do is in `functions`.

#[expect(
    clippy::disallowed_types,
    reason = "the Twig environment takes its extensions as Rc"
)]
use std::rc::Rc;

use twig::TwigCallable;
use twig::extension::Extension;
use twig::util::callable_arguments::Parameter;

/// The function that `rot13` calls, with the name of this crate.
const ROT13: &str = "::reference_extension::functions::rot13";

/// `AcmeCorp\ReferenceExtension\Twig`.
#[derive(Clone, Copy, Debug)]
struct Twig;

/// `rot13` gives HTML.
fn rot13(callable: TwigCallable) -> TwigCallable {
    callable
        .rust(ROT13, vec![Parameter::required("string")])
        .with_defaults()
        .safe(&["html"])
}

impl Extension for Twig {
    fn name(&self) -> &'static str {
        "AcmeCorp\\ReferenceExtension\\Twig"
    }

    fn functions(&self) -> Vec<TwigCallable> {
        vec![rot13(TwigCallable::function("rot13", None))]
    }

    fn filters(&self) -> Vec<TwigCallable> {
        vec![rot13(TwigCallable::filter("rot13", None))]
    }
}

/// Makes the Twig extension.
#[expect(clippy::disallowed_types, reason = "see the import")]
pub fn twig() -> Rc<dyn Extension> {
    Rc::new(Twig)
}
