cmake_minimum_required(VERSION 3.22)
project(mcdiscord CXX)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# Le SDK officiel Discord Social SDK (zip du portail développeur) est à dézipper dans app/src/main/cpp/discord_social_sdk/.
set(SDK "${CMAKE_CURRENT_SOURCE_DIR}/discord_social_sdk")

file(GLOB_RECURSE HEADERS "${SDK}/*/discordpp.h" "${SDK}/discordpp.h")
if(NOT HEADERS)
  message(FATAL_ERROR "discordpp.h introuvable dans ${SDK} : le zip du SDK Discord est mal placé.")
endif()
list(GET HEADERS 0 HEADER)
get_filename_component(SDK_INCLUDE "${HEADER}" DIRECTORY)

# La bibliothèque native du SDK pour l'architecture en cours de compilation (ex. .../arm64-v8a/libdiscord_partner_sdk.so).
file(GLOB_RECURSE LIBS "${SDK}/*/${ANDROID_ABI}/*.so" "${SDK}/${ANDROID_ABI}/*.so")
if(NOT LIBS)
  message(FATAL_ERROR "Aucune bibliothèque .so du SDK Discord pour ${ANDROID_ABI} dans ${SDK}.")
endif()
list(GET LIBS 0 SDK_LIB)

add_library(discord_sdk SHARED IMPORTED)
set_target_properties(discord_sdk PROPERTIES IMPORTED_LOCATION "${SDK_LIB}")

add_library(mcdiscord SHARED discord_jni.cpp)
target_include_directories(mcdiscord PRIVATE "${SDK_INCLUDE}")
target_link_libraries(mcdiscord discord_sdk log)
