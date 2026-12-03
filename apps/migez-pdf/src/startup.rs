//! Native launch arguments and per-file view overrides (#1354).
use migez_ui_egui::MigezApp;

#[derive(Default)]
pub(super) struct Arguments {
    pub files: Vec<String>,
    pub options: Vec<(String, String)>,
    pub control_file: Option<String>,
    pub create_images: bool,
    /// `--combine`: the files go to the Combine files tab.
    pub combine: bool,
    pub new_window: bool,
    pub two_paged: bool,
    pub version: bool,
    pub help: bool,
}

impl Arguments {
    pub fn may_hand_off(&self) -> bool {
        !self.new_window && !self.files.is_empty() && self.options.is_empty() && self.control_file.is_none() && !self.create_images && !self.two_paged
    }

    pub fn parse(args: impl IntoIterator<Item = String>) -> Self {
        let mut parsed = Self::default();
        let mut args = args.into_iter();
        while let Some(a) = args.next() {
            match a.as_str() {
                "--version" => {
                    parsed.version = true;
                    break;
                }
                "-h" | "--help" => {
                    parsed.help = true;
                    break;
                }
                "--control" => parsed.control_file = args.next(),
                "--create-images" => parsed.create_images = true,
                // File Explorer's "Combine files in Pdfrp" (#585): the files go to the Combine
                // files tab, of the running Pdfrp when there is one.
                "--combine" => parsed.combine = true,
                // Pdfrp: File Explorer's "Convert to PDF with Pdfrp". The file goes through
                // Create PDF from file (an image, a text file, or a Word, Excel or PowerPoint file
                // through Office or LibreOffice) into a new, unsaved tab, of the running Pdfrp
                // when there is one: it is opened as File ▸ Open would, which is that flow for them.
                "--create-file" => {
                    if let Some(file) = args.next() {
                        parsed.files.push(super::path_from_arg(file));
                    }
                }
                "--new-window" => parsed.new_window = true,
                "--two-paged" => parsed.two_paged = true,
                flag if flag.starts_with("--two-paged=") => {
                    // It has no value: do not consume the following filename on malformed use.
                    log::warn!("{flag}: use --two-paged without a value");
                }
                flag if flag.starts_with("--") => {
                    let value = args.next().unwrap_or_default();
                    parsed.options.push((flag.trim_start_matches("--").to_string(), value));
                }
                _ => parsed.files.push(super::path_from_arg(a)),
            }
        }
        parsed
    }
}

/// Pdfrp 2.0.0: `--language` before anything else at launch, and the interface language made
/// current ([`MigezApp::use_interface_language`]): a frame sets it only from the first frame on,
/// and until then (the files named at launch, the notices of the app's start) everything would
/// be written in English, once. Returns the other options, which apply after the files open.
pub(super) fn apply_language(app: &mut MigezApp, options: Vec<(String, String)>) -> Vec<(String, String)> {
    let (language, rest): (Vec<_>, Vec<_>) = options.into_iter().partition(|(k, _)| k == "language");
    for (k, v) in language {
        if let Err(e) = app.set_option(&k, &v) {
            log::warn!("--{k} {v}: {e}");
        }
    }
    app.use_interface_language();
    rest
}

/// What a launch opens, before the first frame: the files named on the command line as images to
/// import (`--create-images`), into Combine files (`--combine`), or as documents (after last
/// session's, when that preference is on; `--create-file` is one of these). They open inline, and
/// what is said of them (a UDF or e-invoice conversion's note above the tab, Combine's warnings,
/// a notice) is written once, so in the interface language: it is made current first.
pub(super) fn open_launch(app: &mut MigezApp, files: &[String], create_images: bool, combine: bool, two_paged: bool) {
    app.use_interface_language();
    if create_images {
        if let Err(e) = app.begin_image_import_paths(files) {
            app.notify(e);
        }
    } else if combine {
        app.reopen_last_files(&[]);
        app.combine_paths(files);
    } else {
        // With the preference on, last session's files come back first; files named on
        // the command line open after them, in front (#442).
        app.reopen_last_files(files);
        open_files(app, files, two_paged);
    }
}

pub(super) fn open_files(app: &mut MigezApp, files: &[String], two_paged: bool) {
    for path in files {
        if two_paged {
            // The per-file override wins over initial view without changing saved defaults.
            app.open_path_with_display(path, migez_ui_egui::canvas::PageLayout::TwoUp, false);
        } else {
            app.open_path(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Arguments {
        Arguments::parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn standalone_flag_keeps_files_in_either_position() {
        for args in
            [["--two-paged", "first.pdf", "second.pdf"], ["first.pdf", "--two-paged", "second.pdf"], ["first.pdf", "second.pdf", "--two-paged"]]
        {
            let parsed = parse(&args);
            assert!(parsed.two_paged);
            assert_eq!(parsed.files, ["first.pdf", "second.pdf"]);
            assert!(parsed.options.is_empty());
            assert!(!parsed.may_hand_off());
        }
        let empty = parse(&["--two-paged"]);
        assert!(empty.two_paged && empty.files.is_empty());
        let normal = parse(&["first.pdf", "second.pdf"]);
        assert!(!normal.two_paged);
        assert!(normal.may_hand_off());
        for args in [
            &["--new-window", "first.pdf"][..],
            &["--layout", "two-page", "first.pdf"],
            &["--control", "control.json", "first.pdf"],
            &["--create-images", "first.png"],
        ] {
            assert!(!parse(args).may_hand_off());
        }
    }

    /// Pdfrp: File Explorer's "Convert to PDF with Pdfrp" names one file after
    /// `--create-file`; it is opened (converted) like any file named on the command line and may go
    /// to the running copy. Without a file the flag names nothing.
    #[test]
    fn create_file_names_the_file_to_convert() {
        let parsed = parse(&["--create-file", r"C:\Belgeler\Rapor 2026.docx"]);
        assert_eq!(parsed.files, [r"C:\Belgeler\Rapor 2026.docx"]);
        assert!(parsed.options.is_empty() && !parsed.combine && !parsed.create_images);
        assert!(parsed.may_hand_off(), "a running copy converts it");
        let empty = parse(&["--create-file"]);
        assert!(empty.files.is_empty() && empty.options.is_empty());
        assert!(!empty.may_hand_off());
        // Not taken as a view option with the file as its value.
        let with_file = parse(&["--create-file", "tablo.xlsx", "--new-window"]);
        assert_eq!(with_file.files, ["tablo.xlsx"]);
        assert!(with_file.new_window && with_file.options.is_empty());
    }

    #[test]
    fn existing_layout_options_are_preserved_in_either_order() {
        for args in [["--two-paged", "--layout", "single", "file.pdf"], ["--layout", "single", "--two-paged", "file.pdf"]] {
            let parsed = parse(&args);
            assert!(parsed.two_paged);
            assert_eq!(parsed.files, ["file.pdf"]);
            assert_eq!(parsed.options, [("layout".into(), "single".into())]);
        }
        let parsed = parse(&["--two-paged", "--default-layout", "two-up", "file.pdf"]);
        assert_eq!(parsed.options, [("default-layout".into(), "two-up".into())]);
    }

    #[test]
    fn newer_options_and_version_are_preserved() {
        let parsed = parse(&["--two-paged", "--new-window", "--grid-zoom", "150", "--default-mode", "read", "file:///tmp/a%20b.pdf"]);
        assert!(parsed.two_paged && parsed.new_window);
        assert_eq!(parsed.files, ["/tmp/a b.pdf"]);
        assert_eq!(parsed.options, [("grid-zoom".into(), "150".into()), ("default-mode".into(), "read".into())]);
        assert!(!parsed.may_hand_off());
        let version = parse(&["--two-paged", "--version", "ignored.pdf"]);
        assert!(version.version && version.files.is_empty());
    }

    #[test]
    fn help_keeps_the_headless_early_exit() {
        for flag in ["-h", "--help"] {
            let args = parse(&["--two-paged", flag, "ignored.pdf"]);
            assert!(args.help && args.files.is_empty());
        }
    }

    #[test]
    fn malformed_boolean_does_not_eat_a_file_or_option() {
        let args = parse(&["--two-paged=false", "first.pdf", "--layout", "single", "second.pdf"]);
        assert!(!args.two_paged);
        assert_eq!(args.files, ["first.pdf", "second.pdf"]);
        assert_eq!(args.options, [("layout".into(), "single".into())]);
    }

    #[test]
    fn startup_override_is_per_file_and_does_not_persist() {
        use std::io::Write as _;
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("migez-two-paged-{}-{nonce}.pdf", std::process::id()));
        let mut file = std::fs::OpenOptions::new().create_new(true).write(true).open(&path).unwrap();
        file.write_all(include_bytes!("../../../crates/ui-egui/tests/data/form.pdf")).unwrap();
        drop(file);
        let second_path = path.with_extension("second.pdf");
        std::fs::copy(&path, &second_path).unwrap();
        let text = path.to_str().unwrap();
        let second = second_path.to_str().unwrap();
        for enabled in [false, true] {
            let mut app = MigezApp::new();
            app.set_option("default-layout", "single").unwrap();
            app.open_bytes("restored.pdf", None, include_bytes!("../../../crates/ui-egui/tests/data/form.pdf").to_vec()).unwrap();
            let restored = app.views[0].id;
            open_files(&mut app, &[text.into(), second.into()], enabled);
            assert_eq!(app.views.len(), 3);
            assert_eq!(app.views[0].id, restored);
            assert_eq!(app.views[0].layout, migez_ui_egui::canvas::PageLayout::Single);
            for view in app.views.iter().skip(1) {
                assert_eq!(
                    view.layout,
                    if enabled { migez_ui_egui::canvas::PageLayout::TwoUp } else { migez_ui_egui::canvas::PageLayout::Single }
                );
                assert!(!view.continuous());
            }
            let persisted: serde_json::Value = serde_json::from_str(&app.persist()).unwrap();
            assert_eq!(persisted["default_layout"], "single");
            assert!(persisted.get("two_paged").is_none());
            // Existing --layout applies after the flag to the active document only.
            if enabled {
                app.set_launch_layout("continuous").unwrap();
            } else {
                app.set_option("layout", "continuous").unwrap();
            }
            assert_eq!(app.views[2].layout, migez_ui_egui::canvas::PageLayout::Single);
            assert!(app.views[2].continuous());
            app.set_option("default-layout", "two-up").unwrap();
            assert_eq!(app.view_defaults.layout, migez_ui_egui::canvas::PageLayout::TwoUp);
            assert!(app.view_defaults.continuous);
            open_files(&mut app, &[], enabled);
            assert_eq!(app.views.len(), 3);
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(second_path).unwrap();
    }

    #[test]
    fn explicit_launch_layout_preserves_argument_order_and_active_file() {
        use migez_ui_egui::canvas::PageLayout;
        let path = std::env::temp_dir().join(format!("migez-explicit-layout-{}.pdf", std::process::id()));
        std::fs::write(&path, include_bytes!("../../../crates/ui-egui/tests/data/form.pdf")).unwrap();
        let second_path = path.with_extension("second.pdf");
        std::fs::copy(&path, &second_path).unwrap();
        let names = [path.to_str().unwrap(), second_path.to_str().unwrap()];
        for prefix in [["--two-paged", "--layout", "single"], ["--layout", "single", "--two-paged"]] {
            for count in [1, 2] {
                let args = Arguments::parse(prefix.into_iter().chain(names.iter().take(count).copied()).map(str::to_owned));
                let mut app = MigezApp::new();
                app.set_option("default-layout", "continuous").unwrap();
                app.open_bytes("restored.pdf", None, include_bytes!("../../../crates/ui-egui/tests/data/form.pdf").to_vec()).unwrap();
                open_files(&mut app, &args.files, args.two_paged);
                for (key, value) in args.options {
                    assert_eq!(key, "layout");
                    app.set_launch_layout(&value).unwrap();
                }
                assert_eq!(app.active, Some(count));
                assert!(app.views[0].continuous());
                for view in app.views.iter().skip(1).take(count - 1) {
                    assert_eq!(view.layout, PageLayout::TwoUp);
                }
                assert_eq!(app.views[count].layout, PageLayout::Single);
                assert!(!app.views[count].continuous());
                assert!(app.view_defaults.continuous);
            }
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(second_path).unwrap();
    }
}

/// Pdfrp 2.0.0: what is said at launch is in the interface language, though a frame sets it only
/// from the first frame on (the files named at launch open before it). Turkish, from the catalogs.
#[cfg(test)]
mod language_tests {
    use super::*;
    use migez_ui_egui::i18n::{self, Lang};

    /// What the catalogs make of a UDF file's note and of an unsigned one's caution.
    const UDF_NOTE_TR: &str = "Görünüm UYAP Doküman Editörü'ndekinden farklı olabilir.";

    /// A made-up e-invoice without a stylesheet (Pdfrp's own layout draws it).
    const INVOICE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2" xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2"><cbc:ProfileID>TEMELFATURA</cbc:ProfileID><cbc:ID>ABC2026000000001</cbc:ID><cbc:IssueDate>2026-12-03</cbc:IssueDate><cac:LegalMonetaryTotal><cbc:PayableAmount currencyID="TRY">110.00</cbc:PayableAmount></cac:LegalMonetaryTotal></Invoice>"#;

    /// A folder of its own for `test`, with an unsigned UDF file (the engine's synthetic one) and
    /// the e-invoice above.
    fn files(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("migez-launch-language-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("dilekce.udf"), include_bytes!("../../../crates/engine/tests/data/udf/02-dar-kenar-listeler.udf")).unwrap();
        std::fs::write(dir.join("fatura.xml"), INVOICE).unwrap();
        dir
    }

    /// A Turkish interface, from the settings, while the thread still has the language every thread
    /// starts with, English, as at launch before the first frame.
    fn turkish_app() -> MigezApp {
        i18n::set_current(Lang::EN);
        let mut app = MigezApp::new();
        app.set_option("language", "tr").unwrap();
        assert_eq!(i18n::current().code(), "en", "the setting alone doesn't change the thread's language");
        app
    }

    fn path(dir: &std::path::Path, name: &str) -> String {
        dir.join(name).to_string_lossy().into_owned()
    }

    #[test]
    fn the_language_option_applies_first_and_the_others_wait() {
        if !i18n::catalogs_embedded() {
            eprintln!("skipped: built without craft-i18n (set MIGEZ_I18N_DIR)");
            return;
        }
        i18n::set_current(Lang::EN);
        let mut app = MigezApp::new();
        let rest = apply_language(&mut app, vec![("layout".into(), "single".into()), ("language".into(), "tr".into())]);
        assert_eq!(rest, [("layout".to_string(), "single".to_string())]);
        assert_eq!(i18n::current().code(), "tr");
        i18n::set_current(Lang::EN);
    }

    /// The tab of an e-invoice and of a UDF file named at launch says what it is in Turkish, and so
    /// does the notice of a file that isn't there (an earlier build wrote the note in English).
    #[test]
    fn files_named_at_launch_are_spoken_of_in_the_interface_language() {
        if !i18n::catalogs_embedded() {
            eprintln!("skipped: built without craft-i18n (set MIGEZ_I18N_DIR)");
            return;
        }
        let dir = files("open");
        let browser = migez_engine::einvoice_browser().is_some();
        let mut named = vec![path(&dir, "dilekce.udf"), path(&dir, "yok.pdf")];
        if browser {
            named.insert(0, path(&dir, "fatura.xml"));
        } else {
            eprintln!("e-invoice part skipped: no Edge, Chrome or Chromium is installed");
        }
        let mut app = turkish_app();
        open_launch(&mut app, &named, false, false, false);
        let notes: Vec<String> = app.views.iter().filter_map(|v| v.converted_note.clone()).collect();
        i18n::set_current(Lang::EN);
        let udf = notes.iter().find(|n| n.starts_with("dilekce.udf")).unwrap_or_else(|| panic!("no UDF note: {notes:?}"));
        assert!(udf.starts_with("dilekce.udf, bir UDF dosyasından yeni bir PDF'ye dönüştürüldü.") && udf.ends_with(UDF_NOTE_TR), "{udf}");
        if browser {
            let einvoice = notes.iter().find(|n| n.starts_with("fatura.xml")).unwrap_or_else(|| panic!("no e-invoice note: {notes:?}"));
            assert!(einvoice.starts_with("fatura.xml, bir e-Belge XML dosyasından yeni bir PDF'ye dönüştürüldü."), "{einvoice}");
            assert!(einvoice.contains("Bu PDF, XML dosyasından Pdfrp'nin çizdiği bir görüntüdür"), "{einvoice}");
            assert!(einvoice.ends_with("belgeyi düzenleyenin görünümünden farklıdır."), "Pdfrp's own layout drew it: {einvoice}");
        }
        let notice = app.toast.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
        assert!(notice.starts_with("yok.pdf okunamadı: "), "{notice}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `--combine` at launch: Combine's warning for a UDF file is in Turkish too.
    #[test]
    fn combine_at_launch_warns_in_the_interface_language() {
        if !i18n::catalogs_embedded() {
            eprintln!("skipped: built without craft-i18n (set MIGEZ_I18N_DIR)");
            return;
        }
        let dir = files("combine");
        let mut app = turkish_app();
        open_launch(&mut app, &[path(&dir, "dilekce.udf")], false, true, false);
        i18n::set_current(Lang::EN);
        let notes: Vec<&String> = app.combine_draft.iter().flat_map(|f| f.notes.iter()).collect();
        assert!(notes.iter().any(|n| n.contains(UDF_NOTE_TR)), "{notes:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod repeated_file_tests {
    use super::*;

    #[test]
    fn a_repeated_file_reuses_its_tab_and_receives_the_launch_override() {
        use migez_ui_egui::canvas::PageLayout;
        let path = std::env::temp_dir().join(format!("migez-repeated-startup-{}.pdf", std::process::id()));
        std::fs::write(&path, include_bytes!("../../../crates/ui-egui/tests/data/form.pdf")).unwrap();
        let name = path.to_str().unwrap().to_string();
        let mut app = MigezApp::new();
        app.set_option("default-layout", "continuous").unwrap();
        app.open_path(&name);
        let original = app.views[0].id;
        open_files(&mut app, &[name.clone(), name], true);
        assert_eq!(app.views.len(), 1);
        assert_eq!(app.views[0].id, original);
        assert_eq!(app.views[0].layout, PageLayout::TwoUp);
        assert!(!app.views[0].continuous());
        app.set_launch_layout("single").unwrap();
        assert_eq!(app.views[0].layout, PageLayout::Single);
        assert!(app.view_defaults.continuous);
        std::fs::remove_file(path).unwrap();
    }
}
