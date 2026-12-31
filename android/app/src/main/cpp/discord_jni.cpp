// Pont JNI minimal vers le SDK officiel Discord Social SDK : publie / efface la présence (« Rich Presence »).
// Écrit d'après la documentation du SDK ; non testé avec le vrai SDK au moment de l'écriture.
#define DISCORDPP_IMPLEMENTATION
#include "discordpp.h"

#include <android/log.h>
#include <jni.h>

#include <map>
#include <memory>
#include <mutex>
#include <string>

namespace {
std::shared_ptr<discordpp::Client> g_client;
// un client par application Discord (Deezer, Spotify), gardé : le détruire au changement de lecteur perdait l'effacement
// encore en file, et le statut de l'ancien lecteur restait sur le profil
std::map<jlong, std::shared_ptr<discordpp::Client>> g_clients;
std::mutex g_mutex;
std::string g_last_error;

std::string str(JNIEnv* env, jbyteArray a) {
    if (!a) return {};
    jsize n = env->GetArrayLength(a);
    std::string s(static_cast<size_t>(n), '\0');
    env->GetByteArrayRegion(a, 0, n, reinterpret_cast<jbyte*>(s.data()));
    return s;
}
}  // namespace

extern "C" {

JNIEXPORT jboolean JNICALL Java_com_musiccompagnon_app_DiscordNative_nativeInit(JNIEnv*, jclass, jlong appId) {
    std::lock_guard<std::mutex> lock(g_mutex);
    auto& client = g_clients[appId];
    if (!client) {
        client = std::make_shared<discordpp::Client>();
        client->SetApplicationId(static_cast<uint64_t>(appId));
    }
    g_client = client;
    g_last_error.clear();
    return JNI_TRUE;
}

JNIEXPORT void JNICALL Java_com_musiccompagnon_app_DiscordNative_nativeUpdate(
    JNIEnv* env, jclass, jbyteArray name, jbyteArray details, jbyteArray state, jbyteArray image, jbyteArray imageText,
    jlong startMs, jlong endMs) {
    std::lock_guard<std::mutex> lock(g_mutex);
    if (!g_client) return;

    discordpp::Activity activity;
    activity.SetType(discordpp::ActivityTypes::Listening);
    activity.SetName(str(env, name));
    activity.SetDetails(str(env, details));
    activity.SetState(str(env, state));

    if (image) {
        discordpp::ActivityAssets assets;
        assets.SetLargeImage(str(env, image));
        if (imageText) assets.SetLargeText(str(env, imageText));
        activity.SetAssets(assets);
    }

    discordpp::ActivityTimestamps ts;
    ts.SetStart(static_cast<uint64_t>(startMs));
    if (endMs > 0) ts.SetEnd(static_cast<uint64_t>(endMs));
    activity.SetTimestamps(ts);

    g_client->UpdateRichPresence(activity, [](discordpp::ClientResult result) {
        std::lock_guard<std::mutex> l(g_mutex);
        if (!result.Successful()) {
            g_last_error = result.Error();
            __android_log_print(ANDROID_LOG_WARN, "MusicCompagnon", "Discord : %s", g_last_error.c_str());
        } else {
            g_last_error.clear();
        }
    });
}

JNIEXPORT void JNICALL Java_com_musiccompagnon_app_DiscordNative_nativeClear(JNIEnv*, jclass) {
    std::lock_guard<std::mutex> lock(g_mutex);
    if (g_client) g_client->ClearRichPresence();
}

JNIEXPORT void JNICALL Java_com_musiccompagnon_app_DiscordNative_nativeTick(JNIEnv*, jclass) {
    discordpp::RunCallbacks();
}

JNIEXPORT jstring JNICALL Java_com_musiccompagnon_app_DiscordNative_nativeLastError(JNIEnv* env, jclass) {
    std::lock_guard<std::mutex> lock(g_mutex);
    return env->NewStringUTF(g_last_error.c_str());
}

}  // extern "C"
