use gtk::{gdk, gio, prelude::*};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Application {
    pub id: String,
    pub name: String,
}

pub(crate) struct NotLaunched;

pub(crate) fn installed() -> Vec<Application> {
    gio::AppInfo::all()
        .into_iter()
        .filter(AppInfoExt::should_show)
        .filter_map(|info| {
            Some(Application {
                id: info.id()?.into(),
                name: info.display_name().into(),
            })
        })
        .collect()
}

pub(crate) fn resolve(installed: Vec<Application>, requested: &str) -> Option<Application> {
    let wanted = words(requested);
    if wanted.is_empty() {
        return None;
    }
    let (exact, others): (Vec<_>, Vec<_>) = installed
        .into_iter()
        .partition(|application| same_name(&application.name, requested));
    if !exact.is_empty() {
        return only(exact);
    }
    only(
        others
            .into_iter()
            .filter(|application| contains_words(&words(&application.name), &wanted))
            .collect(),
    )
}

pub(crate) fn open_text(resolved: Option<&Application>, requested: &str) -> String {
    match resolved {
        Some(application) => format!("Open {}", application.name),
        None => format!("Open \"{}\"", requested.trim()),
    }
}

pub(crate) fn launch(application: &Application) -> Result<(), NotLaunched> {
    let info = gio::AppInfo::all()
        .into_iter()
        .find(|info| info.id().is_some_and(|id| id == application.id.as_str()))
        .ok_or(NotLaunched)?;
    let context = gdk::Display::default().and_then(|display| display.app_launch_context());
    info.launch(&[], context.as_ref()).map_err(|_| NotLaunched)
}

fn same_name(name: &str, requested: &str) -> bool {
    name.trim().to_lowercase() == requested.trim().to_lowercase()
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn contains_words(name: &[String], wanted: &[String]) -> bool {
    name.windows(wanted.len()).any(|window| window == wanted)
}

fn only(mut candidates: Vec<Application>) -> Option<Application> {
    let single = candidates.pop()?;
    candidates.is_empty().then_some(single)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn application(id: &str, name: &str) -> Application {
        Application {
            id: id.into(),
            name: name.into(),
        }
    }

    fn catalog() -> Vec<Application> {
        vec![
            application("google-chrome.desktop", "Google Chrome"),
            application("firefox.desktop", "Firefox"),
            application("org.gnome.Terminal.desktop", "Terminal"),
            application("xterm.desktop", "XTerm Terminal"),
            application("libreoffice-writer.desktop", "LibreOffice Writer"),
            application("libreoffice-calc.desktop", "LibreOffice Calc"),
        ]
    }

    fn resolved(requested: &str) -> Option<String> {
        resolve(catalog(), requested).map(|application| application.id)
    }

    #[test]
    fn the_name_is_compared_without_case_or_surrounding_whitespace() {
        assert_eq!(resolved("  FIREFOX "), Some("firefox.desktop".into()));
        assert_eq!(
            resolved("google chrome"),
            Some("google-chrome.desktop".into())
        );
    }

    #[test]
    fn an_exact_display_name_wins_over_partial_matches() {
        assert_eq!(
            resolved("Terminal"),
            Some("org.gnome.Terminal.desktop".into())
        );
    }

    #[test]
    fn a_partial_name_must_match_whole_words() {
        assert_eq!(resolved("Chrome"), Some("google-chrome.desktop".into()));
        assert_eq!(
            resolved("writer"),
            Some("libreoffice-writer.desktop".into())
        );
        assert_eq!(resolved("Fire"), None);
        assert_eq!(resolved("Chrome Google"), None);
        assert_eq!(resolved("Office"), None);
    }

    #[test]
    fn several_or_no_candidates_do_not_resolve() {
        assert_eq!(resolved("LibreOffice"), None);
        assert_eq!(resolved("Spotify"), None);
        assert_eq!(resolved("   "), None);
        assert_eq!(resolve(Vec::new(), "Firefox"), None);
    }

    #[test]
    fn several_applications_with_the_same_name_do_not_resolve() {
        let twins = vec![
            application("firefox.desktop", "Firefox"),
            application("org.mozilla.firefox.desktop", "Firefox"),
        ];
        assert_eq!(resolve(twins, "Firefox"), None);
    }

    #[test]
    fn the_step_names_the_real_application_or_quotes_the_request() {
        let chrome = application("google-chrome.desktop", "Google Chrome");
        assert_eq!(open_text(Some(&chrome), "chrome"), "Open Google Chrome");
        assert_eq!(open_text(None, " Spotify "), "Open \"Spotify\"");
    }
}
