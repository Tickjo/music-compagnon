cmake_minimum_required(VERSION 3.22)
project(mcdiscord CXX)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# Le SDK officiel arrive par l'AAR app/libs/discord_partner_sdk.aar (Prefab : en-têtes + bibliothèque native par architecture).
find_package(discord_partner_sdk REQUIRED CONFIG)

add_library(mcdiscord SHARED discord_jni.cpp)
target_link_libraries(mcdiscord discord_partner_sdk::discord_partner_sdk log)
