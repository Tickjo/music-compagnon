//! Windows : intègre l'icône (assets/logo.ico) dans le .exe — icône de l'exécutable dans l'Explorateur, la barre des tâches
//! et les raccourcis. Sur les autres systèmes, ce script ne fait rien.

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_icon();
    }
}

fn embed_icon() {
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/logo.ico");
    res.set("ProductName", "Music Compagnon");
    res.set("FileDescription", "Music Compagnon : musique Deezer / Spotify vers Discord, overlay et Minecraft");
    res.set("CompanyName", "Music Compagnon");
    res.set("InternalName", "music-compagnon");
    res.set("OriginalFilename", "music-compagnon.exe");
    res.set("LegalCopyright", "Music Compagnon");
    if let Err(e) = res.compile() {
        // pas de compilateur de ressources : on ne bloque pas la compilation, l'exécutable est juste sans icône
        println!("cargo:warning=icône non intégrée à l'exécutable : {e}");
    }
}

