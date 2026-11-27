# kwin-fractal: nested docking + zoomable camera for KWin.
# Private, non-commercial use only (see LICENSES/ and README.md).
cmake_minimum_required(VERSION 3.22)
project(kwin-fractal VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

find_package(ECM 6.0 REQUIRED NO_MODULE)
list(APPEND CMAKE_MODULE_PATH ${ECM_MODULE_PATH})
include(KDEInstallDirs)
include(KDECMakeSettings)
include(KDECompilerSettings NO_POLICY_SCOPE)

find_package(Qt6 REQUIRED COMPONENTS Core Gui DBus Quick Widgets)
find_package(KF6 REQUIRED COMPONENTS CoreAddons Config GlobalAccel KCMUtils StatusNotifierItem)
find_package(KWin REQUIRED)
find_package(Corrosion REQUIRED)

# Rust core: a static lib plus the cxx-generated bridge header, which build.rs
# copies into ${FRACTAL_CXXBRIDGE_DIR}.
set(FRACTAL_CXXBRIDGE_DIR ${CMAKE_BINARY_DIR}/cxxbridge)
corrosion_import_crate(MANIFEST_PATH core/Cargo.toml CRATES fractal-core CRATE_TYPES staticlib)
corrosion_set_env_vars(fractal_core FRACTAL_CXXBRIDGE_DIR=${FRACTAL_CXXBRIDGE_DIR})

add_subdirectory(src)
