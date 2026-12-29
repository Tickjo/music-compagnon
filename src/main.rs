// Sous Windows (version release) : pas de fenêtre de terminal. Le journal est affiché dans l'interface.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use music_compagnon::{config, gui, logbuf::LogBuf, manager::Manager};

fn main() {
    // Mode applicateur de mise à jour : lancé depuis la copie préparée, avant toute autre initialisation.
    {
        let a: Vec<String> = std::env::args().skip(1).collect();
        if a.first().is_some_and(|x| x == "--apply-update") {
            let dir = config::config_dir();
            let code = match a.get(1) {
                Some(t) => music_compagnon::update::run_helper(std::path::Path::new(t), |m| music_compagnon::startlog::note(&dir, m)),
                None => 2,
            };
            std::process::exit(code);
        }
    }
    music_compagnon::crash::install(config::config_dir());
    let logs = LogBuf::default();
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).with_writer(logs.clone()).init();

    let dir = config::config_dir();
    // Touche d'un téléphone (PhoneBox) : on passe l'action à l'application ouverte et on repart, sans rien ouvrir.
    let mut raw = std::env::args().skip(1);
    if raw.next().as_deref() == Some("--do") {
        let done = match (music_compagnon::phonebox::action_of(raw), config::load_bridge(&dir), tokio::runtime::Builder::new_current_thread().enable_all().build()) {
            (Some(action), Ok(b), Ok(rt)) => rt.block_on(music_compagnon::phonebox::send_action(b.port, &b.token, &action)),
            _ => Err("usage : --do <action>".into()),
        };
        if let Err(e) = done {
            eprintln!("Erreur : {e}");
            std::process::exit(1);
        }
        return;
    }
    let (bridge, mut settings) = match (config::load_bridge(&dir), config::load_settings(&dir)) {
        (Ok(b), Ok(s)) => (b, s),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("Erreur : lecture de la configuration impossible : {e}");
            std::process::exit(1);
        }
    };

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Music Compagnon\n\n  (sans option)  ouvre l'interface graphique\n  --minimized    démarre masqué dans la zone de notification (Windows)\n  --headless     sans interface (console, Ctrl+C pour quitter)\n  --show-token   affiche le jeton de l'extension\n  --do <action>  commande l'application ouverte (touches PhoneBox)\n\nConfiguration : {}",
            dir.display()
        );
        return;
    }
    if args.iter().any(|a| a == "--show-token") {
        println!("{}", bridge.token);
        return;
    }

    music_compagnon::startlog::note(&dir, &format!("lancement v{} args={args:?} exe={:?}", music_compagnon::update::CURRENT_VERSION, std::env::current_exe().ok()));

    // Déjà lancée : on met l'instance existante au premier plan (sauf au démarrage automatique, silencieux) et on quitte.
    // Démarrage automatique / relance après mise à jour : l'ancienne instance peut mettre quelques secondes à se terminer, on patiente.
    let quiet = args.iter().any(|a| a == "--minimized" || a == "--after-update");
    let mut first = music_compagnon::single::acquire(!quiet);
    if !first && quiet {
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if music_compagnon::single::acquire(false) {
                first = true;
                break;
            }
        }
    }
    if !first {
        music_compagnon::startlog::note(&dir, "une autre instance tourne déjà : on quitte");
        return;
    }
    // Reste d'une mise à jour précédente (ancien .exe renommé)
    if let Ok(exe) = std::env::current_exe() {
        music_compagnon::update::cleanup_old(&exe);
    }

    // L'installateur a pu inscrire le démarrage avec Windows (case cochée) : le réglage de l'application doit le refléter.
    if !settings.launch_with_windows && music_compagnon::autostart::is_registered() {
        settings.launch_with_windows = true;
        let _ = config::save_settings(&dir, &settings);
    }
    music_compagnon::autostart::refresh(settings.launch_with_windows);
    music_compagnon::i18n::set(music_compagnon::i18n::initial(
        settings.language,
        music_compagnon::autostart::installer_language().as_deref(),
        music_compagnon::i18n::system_locale().as_deref(),
    ));

    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime tokio");
    let mgr = Manager::new(rt.handle().clone(), dir.clone(), bridge, settings);
    mgr.start();
    mgr.start_cover_cache();
    {
        let m = mgr.clone();
        let d = dir.clone();
        let m2 = mgr.clone();
        mgr.updater.start_background(
            rt.handle(),
            move || m.settings().check_updates,
            move |msg| {
                tracing::info!("{msg}");
                music_compagnon::startlog::note(&d, msg);
            },
            move |version| {
                if m2.settings().notify_updates {
                    let (title, body) = music_compagnon::notify::update_text(version);
                    music_compagnon::notify::show(&title, &body);
                }
            },
        );
    }
    tracing::info!("Music Compagnon démarré (config : {})", dir.display());

    if args.iter().any(|a| a == "--headless") {
        rt.block_on(async {
            let _ = tokio::signal::ctrl_c().await;
        });
    } else if let Err(e) = gui::run(mgr.clone(), rt.handle().clone(), logs, args.iter().any(|a| a == "--minimized")) {
        eprintln!("Erreur d'interface : {e}");
    }

    // Arrêt propre : statut Discord vidé, connexions fermées, port libéré.
    rt.block_on(mgr.shutdown());
}
