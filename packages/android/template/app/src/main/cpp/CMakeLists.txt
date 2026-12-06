cmake_minimum_required(VERSION 3.22.1)
project("pingnative_jni" LANGUAGES C)

add_library(pingnative_app_aot SHARED IMPORTED)
set_target_properties(
    pingnative_app_aot
    PROPERTIES
    IMPORTED_LOCATION "${CMAKE_SOURCE_DIR}/../jniLibs/${ANDROID_ABI}/libpingnative_app_aot.so"
    IMPORTED_SONAME "libpingnative_app_aot.so"
)

add_library(pingnative_jni SHARED pingnative_jni.c)

target_link_libraries(
    pingnative_jni
    pingnative_app_aot
    log
)
