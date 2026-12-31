//! Helios is taken off this computer from the settings. The script is a real one that only writes down what it was asked.
use super::*;
use helios_screens::Leaving;

/// With a script that ends like this.
fn with(name: &str, ends: &str) -> Bench {
    let folder = std::env::temp_dir().join(format!("helios-app-{name}-{}", std::process::id()));
    let (app, models) = (folder.join("Helios.app"), folder.join("Models"));
    std::fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    std::fs::create_dir_all(models.join("maker")).unwrap();
    std::fs::File::create(models.join("maker/model.gguf")).unwrap().set_len(270_000_000).unwrap();
    let script = app.join("Contents/Resources/uninstall.sh");
    std::fs::write(&script, format!("echo \"$HELIOS_OUT|$*\" > \"$(dirname \"$0\")/asked\"\n{ends}\n")).unwrap();
    LEAVER.set(Some(Leaver { script, app, models }));
    let b = Bench::known(name);
    b.app.show_settings();
    b
}
fn settings(b: &Bench) -> SettingsWindow {
    b.app.windows.borrow().settings.as_ref().unwrap().clone_strong()
}
fn asked(b: &Bench) -> Option<String> {
    std::fs::read_to_string(b.folder.join("Helios.app/Contents/Resources/asked")).ok()
}

#[test]
fn only_what_was_said_yes_to_is_deleted() {
    for (place, (data, models, words)) in
        [(false, false, "--yes"), (true, false, "--yes --data"), (false, true, "--yes --models"), (true, true, "--yes --data --models")].into_iter().enumerate()
    {
        let b = with(&format!("leave-{place}"), "");
        let leaving = settings(&b);
        let leaving = leaving.global::<Leaving>();
        assert!(leaving.get_possible() && !leaving.get_data() && !leaving.get_models(), "nothing is chosen by itself");
        leaving.invoke_look();
        assert_eq!(leaving.get_models_size(), "270 MB");
        b.desk.take_log();
        b.desk.answers.borrow_mut().push(false);
        leaving.invoke_go(data, models);
        assert!(b.desk.take_log().contains(&"Remove Helios from this computer?".into()) && !leaving.get_goes());
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(asked(&b), None, "no means no");
        b.desk.answers.borrow_mut().push(true);
        leaving.invoke_go(data, models);
        assert!(leaving.get_goes() && leaving.get_problem().is_empty());
        b.until("the script", |b| asked(b).is_some_and(|line| line.ends_with('\n')));
        assert_eq!(asked(&b).unwrap().trim(), format!("{}|{words}", b.folder.display()));
    }
}

#[test]
fn a_copy_that_cannot_do_it_does_not_offer_it() {
    let b = Bench::known("leave-not");
    b.app.show_settings();
    assert!(!settings(&b).global::<Leaving>().get_possible());
    b.app.remove_helios(true, true); // asks nothing and does nothing
}
