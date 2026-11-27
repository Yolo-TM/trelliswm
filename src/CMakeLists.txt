kcoreaddons_add_plugin(kwin_effect_fractal INSTALL_NAMESPACE "kwin/effects/plugins")

target_sources(kwin_effect_fractal PRIVATE
    kwin/fractaleffect.cpp
    kwin/inputfilter.cpp
    kwin/plugin.cpp
    ui/overlays.qrc
)

# KDECompilerSettings disables exceptions; cxx's Rust boundary needs them.
kde_target_enable_exceptions(kwin_effect_fractal PRIVATE)

target_include_directories(kwin_effect_fractal PRIVATE ${FRACTAL_CXXBRIDGE_DIR})
add_dependencies(kwin_effect_fractal cargo-build_fractal_core)

target_link_libraries(kwin_effect_fractal PRIVATE
    KWin::kwin
    Qt6::Core Qt6::Gui Qt6::DBus Qt6::Quick
    KF6::CoreAddons KF6::ConfigCore KF6::GlobalAccel KF6::StatusNotifierItem Qt6::Widgets
    fractal_core
)

# The settings page, found through "X-KDE-ConfigModule" in the effect's metadata.
kcoreaddons_add_plugin(kwin_fractal_config INSTALL_NAMESPACE "kwin/effects/configs")
target_sources(kwin_fractal_config PRIVATE config/fractalconfig.cpp)
target_link_libraries(kwin_fractal_config PRIVATE
    Qt6::Widgets Qt6::DBus
    KF6::KCMUtils KF6::ConfigCore KF6::CoreAddons
)
