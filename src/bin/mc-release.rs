//! Outil de l'éditeur (à ne PAS distribuer) : clés de signature et annonces de mise à jour.
//!
//!   mc-release keygen
//!       crée `update_secret_key.txt` (clé SECRÈTE : à garder pour toi, ne jamais la partager ni la mettre sur GitHub)
//!       et affiche la clé publique à copier dans `assets/update_public_key.txt` (puis recompiler).
//!   mc-release sign --exe music-compagnon.exe --version 1.3.0 --url https://…/music-compagnon.exe [--notes "texte"] [--key update_secret_key.txt] [--out update.json]
//!       calcule l'empreinte de l'exécutable, signe l'annonce et écrit `update.json` à publier à l'adresse de `assets/update_url.txt`.

use ed25519_dalek::{Signer, SigningKey};
use music_compagnon::update::{Manifest, hex, parse_version, sha256_hex, signed_message, unhex, url_allowed};
use std::path::Path;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn fail(msg: &str) -> ! {
    eprintln!("Erreur : {msg}");
    std::process::exit(1)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("keygen") => keygen(),
        Some("sign") => sign(&args),
        _ => {
            println!("Usage :\n  mc-release keygen\n  mc-release sign --exe <fichier> --version <x.y.z> --url <https://…> [--notes <texte>] [--key <fichier>] [--out <fichier>]");
        }
    }
}

fn keygen() {
    let path = Path::new("update_secret_key.txt");
    if path.exists() {
        fail("update_secret_key.txt existe déjà (le remplacer rendrait toutes les installations existantes incapables de se mettre à jour).");
    }
    let secret: [u8; 32] = rand::random();
    let key = SigningKey::from_bytes(&secret);
    std::fs::write(path, hex(&secret)).unwrap_or_else(|e| fail(&format!("écriture impossible : {e}")));
    println!("Clé secrète écrite dans update_secret_key.txt : garde-la précieusement, ne la partage JAMAIS.");
    println!("Clé publique (à écrire dans assets/update_public_key.txt, puis recompiler le programme) :\n{}", hex(&key.verifying_key().to_bytes()));
}

fn sign(args: &[String]) {
    let exe = arg(args, "--exe").unwrap_or_else(|| fail("--exe manquant"));
    let version = arg(args, "--version").unwrap_or_else(|| fail("--version manquant"));
    let url = arg(args, "--url").unwrap_or_else(|| fail("--url manquant"));
    if parse_version(&version).is_none() {
        fail("version illisible (attendu : 1.3.0)");
    }
    if !url_allowed(&url) {
        fail("l'adresse de téléchargement doit commencer par https://");
    }
    // Clé secrète : fichier `--key` (par défaut update_secret_key.txt), ou variable d'environnement MC_SECRET_KEY (publication automatique GitHub)
    let key_path = arg(args, "--key").unwrap_or_else(|| "update_secret_key.txt".into());
    let key_text = std::fs::read_to_string(&key_path).ok().or_else(|| std::env::var("MC_SECRET_KEY").ok());
    let secret: [u8; 32] = key_text
        .and_then(|t| unhex(&t))
        .and_then(|b| b.try_into().ok())
        .unwrap_or_else(|| fail(&format!("clé secrète introuvable ({key_path} ou variable MC_SECRET_KEY) ; crée-la avec : mc-release keygen")));
    let bytes = std::fs::read(&exe).unwrap_or_else(|e| fail(&format!("{exe} illisible : {e}")));
    let sha = sha256_hex(&bytes);
    let signature = hex(&SigningKey::from_bytes(&secret).sign(&signed_message(&version, &url, &sha)).to_bytes());
    let m = Manifest { version, url, sha256: sha, notes: arg(args, "--notes").unwrap_or_default(), signature };
    let out = arg(args, "--out").unwrap_or_else(|| "update.json".into());
    std::fs::write(&out, serde_json::to_string_pretty(&m).unwrap()).unwrap_or_else(|e| fail(&format!("écriture impossible : {e}")));
    println!("{out} écrit (version {}, SHA-256 {}). Publie {exe} à l'adresse indiquée, PUIS {out} à l'adresse des mises à jour.", m.version, m.sha256);
}
