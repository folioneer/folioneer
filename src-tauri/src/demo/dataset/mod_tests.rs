use super::*;

// DEM-011A — French, German, British English; any other language has none.
#[test]
fn dem_011a_a_language_has_its_countrys_demo() {
    for (language, demo) in [
        ("fr", Some(Demo::France)),
        ("fr-CA", Some(Demo::France)),
        ("de-DE", Some(Demo::Germany)),
        ("de", Some(Demo::Germany)),
        ("en-GB", Some(Demo::UnitedKingdom)),
        ("en_gb", Some(Demo::UnitedKingdom)),
        ("en-US", None),
        ("en", None),
        ("es-ES", None),
        ("", None),
    ] {
        assert_eq!(Demo::of_language(language), demo, "{language}");
    }
}
