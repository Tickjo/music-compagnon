//! Bot Discord global : l'application envoie ses pistes (Ogg/Opus) à un serveur `mc-bot` qui les joue dans le salon vocal de
//! l'utilisateur. Le jeton du bot n'est jamais dans l'application ; l'utilisateur s'identifie avec son propre compte Discord (OAuth2).

pub mod encode;
