//! How the game is shown: the window, shadows and edges, as the player likes.

use crate::files::Settings;
use bevy::camera::visibility::RenderLayers;
use bevy::light::{CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap};
use bevy::prelude::*;
use bevy::window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode};

pub fn plugin(app: &mut App) {
    app.add_systems(Update, show);
}

/// How shadows are drawn: none, those that are near, or all.
pub const SHADOWS: [&str; 3] = ["Off", "Near", "All"];

/// Only when something changed: a window that is told its mode again flickers.
fn show(settings: Res<Settings>, mut last: Local<Option<Settings>>, mut window: Single<&mut Window, With<PrimaryWindow>>, camera: Single<(&mut Msaa, Has<RenderLayers>), With<Camera3d>>, mut sun: Single<(&mut DirectionalLight, &mut CascadeShadowConfig)>, mut map: ResMut<DirectionalLightShadowMap>) {
    if last.as_ref() == Some(&*settings) {
        return;
    }
    let was = last.replace(settings.clone()).unwrap_or_default();
    // The usual settings are what the window begins with.
    if was.full != settings.full {
        window.mode = if settings.full { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed };
    }
    if was.vsync != settings.vsync {
        window.present_mode = if settings.vsync { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync };
    }
    let mut msaa = camera.into_inner().0;
    msaa.set_if_neq(if settings.smooth { Msaa::Sample4 } else { Msaa::Off });
    if was.shadows != settings.shadows {
        let (light, cascades) = &mut *sun;
        light.shadow_maps_enabled = settings.shadows > 0;
        **cascades = shadows(settings.shadows).build();
        map.size = if settings.shadows > 1 { 2048 } else { 1024 };
    }
}

pub fn shadows(how: usize) -> CascadeShadowConfigBuilder {
    if how > 1 { CascadeShadowConfigBuilder { first_cascade_far_bound: 40.0, maximum_distance: 900.0, ..default() } } else { CascadeShadowConfigBuilder { num_cascades: 2, first_cascade_far_bound: 40.0, maximum_distance: 250.0, ..default() } }
}
