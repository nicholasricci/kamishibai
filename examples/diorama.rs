//! A tiny 2.5HD diorama: a pixel-art hero walking in a lit 3D scene.
//!
//! Run with: `cargo run --example diorama`
//!
//! Controls:
//! - WASD / arrow keys: walk
//! - Space: place a stone block (an undoable edit command)
//! - Z: undo, Y: redo
//! - F5: save, F9: load
//! - F6: toggle Play / Stop
//! - F7/F8: set the spawn point / goal at the hero’s current tile
//! - Click a block in the hierarchy and move it with the inspector
//! - Click a block in the scene to select it

#[path = "diorama/editor.rs"]
mod editor;

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use kamishibai::prelude::*;

// Each pose has a 16-row upper body and eight rows for the legs.
const HERO_SOUTH: [&str; 16] = [
    "................",
    "................",
    "................",
    ".....kkkkkk.....",
    "....khhhhhhk....",
    "...khhhhhhhhk...",
    "...khhhhhhhhk...",
    "...khssssshhk...",
    "...ksskssksk....",
    "...ksskssksk....",
    "....kssssssk....",
    ".....kssssk.....",
    "....kkrrrrkk....",
    "...krrrrrrrrk...",
    "..ksrrryyrrrsk..",
    "..kskrrrrrrksk..",
];

const HERO_NORTH: [&str; 16] = [
    "................",
    "................",
    "................",
    ".....kkkkkk.....",
    "....khhhhhhk....",
    "...khhhhhhhhk...",
    "...khhhhhhhhk...",
    "...khhhhhhhhk...",
    "...khhhhhhhhk...",
    "...khhhhhhhhk...",
    "....khhhhhk.....",
    ".....khhhk......",
    "....kkrrrrkk....",
    "...krrhrrhrrk...",
    "..ksrrhrrhrrsk..",
    "..kskrrrrrrksk..",
];

const HERO_EAST: [&str; 16] = [
    "................",
    "................",
    "................",
    ".....kkkkkk.....",
    "....khhhhhhk....",
    "....khhhhhhhk...",
    "....khhhhhshk...",
    "....khhhhsskk...",
    "....khhhssksk...",
    ".....khhsssssk..",
    "......ksssssk...",
    "......kssssk....",
    ".....krrrrk.....",
    ".....krrrrrk....",
    ".....krsrryk....",
    ".....krskrrk....",
];

const HERO_LEGS: [[&str; 8]; 3] = [
    [
        "...k.krrrrk.k...",
        ".....kbbbbk.....",
        ".....kbbbbk.....",
        ".....kbkkbk.....",
        ".....kbkkbk.....",
        ".....kbkkbk.....",
        "....kbbkkbbk....",
        "....kkkkkkkk....",
    ],
    [
        "...k.krrrrk.k...",
        ".....kbbbbk.....",
        ".....kbbbbk.....",
        ".....kbkkbk.....",
        "....kbbkkbbk....",
        "....kbbkkkkk....",
        "...kbbbk........",
        "...kkkkk........",
    ],
    [
        "...k.krrrrk.k...",
        ".....kbbbbk.....",
        ".....kbbbbk.....",
        ".....kbkkbk.....",
        "....kbbkkbbk....",
        "....kkkkkbbk....",
        "........kbbbk...",
        "........kkkkk...",
    ],
];

const TREE: [&str; 24] = [
    "......kkkk......",
    "....kkggggkk....",
    "...kggGGggggk...",
    "..kggGGggggggk..",
    "..kgGGgggggdgk..",
    ".kgggggggggddgk.",
    ".kggGGgggggdggk.",
    ".kgGGgggggggdgk.",
    ".kgggggggddgggk.",
    "..kggggggddggk..",
    "..kgggGGgggggk..",
    "...kggGgggddk...",
    "....kkggggkk....",
    "......kttk......",
    "......kttk......",
    "......kttk......",
    "......kttk......",
    ".....ktttTk.....",
    ".....kttttk.....",
    "....ktttttTk....",
    "................",
    "................",
    "................",
    "................",
];

fn palette(c: char) -> [u8; 4] {
    match c {
        'k' => [34, 28, 40, 255],    // outline
        'h' => [92, 58, 38, 255],    // hair
        's' => [240, 196, 160, 255], // skin
        'r' => [176, 48, 56, 255],   // tunic
        'y' => [232, 192, 72, 255],  // belt buckle
        'b' => [70, 62, 90, 255],    // boots
        'g' => [72, 140, 72, 255],   // leaves
        'G' => [120, 184, 96, 255],  // leaves, lit
        'd' => [44, 96, 60, 255],    // leaves, shade
        't' => [110, 74, 50, 255],   // trunk
        'T' => [80, 52, 36, 255],    // trunk, shade
        _ => [0, 0, 0, 0],
    }
}

/// Turns ASCII art into a texture, so this example needs no asset files.
fn image_from_art(art: &[&str]) -> Image {
    let width = art[0].len() as u32;
    let height = art.len() as u32;
    let data = art
        .iter()
        .flat_map(|row| row.chars().flat_map(palette))
        .collect();
    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Facing {
    South,
    North,
    East,
    West,
}

impl Facing {
    fn from_movement(direction: Vec3) -> Option<Self> {
        if direction == Vec3::ZERO {
            return None;
        }
        // Diagonal movement uses the horizontal pose.
        if direction.x.abs() >= direction.z.abs() {
            return Some(if direction.x > 0.0 {
                Self::East
            } else {
                Self::West
            });
        }
        Some(if direction.z > 0.0 {
            Self::South
        } else {
            Self::North
        })
    }

    fn forward(self) -> Vec3 {
        match self {
            Self::South => Vec3::Z,
            Self::North => Vec3::NEG_Z,
            Self::East => Vec3::X,
            Self::West => Vec3::NEG_X,
        }
    }

    fn frames(self, images: &mut Assets<Image>) -> [Handle<Image>; 3] {
        let body = match self {
            Self::South => HERO_SOUTH,
            Self::North => HERO_NORTH,
            Self::East | Self::West => HERO_EAST,
        };
        HERO_LEGS.map(|legs| {
            let rows: Vec<_> = body
                .into_iter()
                .chain(legs)
                .map(|row| match self {
                    Self::West => row.chars().rev().collect::<String>(),
                    _ => row.to_owned(),
                })
                .collect();
            let art: Vec<_> = rows.iter().map(String::as_str).collect();
            images.add(image_from_art(&art))
        })
    }
}

#[derive(Component)]
struct Hero {
    facing: Facing,
    walk_seconds: Option<f32>,
    frames: [[Handle<Image>; 3]; 4],
}

impl Hero {
    const STEP_SECONDS: f32 = 0.12;
    const WALK_CYCLE: [usize; 4] = [1, 0, 2, 0];

    fn new(images: &mut Assets<Image>) -> Self {
        Self {
            facing: Facing::South,
            walk_seconds: None,
            frames: [Facing::South, Facing::North, Facing::East, Facing::West]
                .map(|facing| facing.frames(images)),
        }
    }

    fn frame(&self) -> &Handle<Image> {
        let frame = self.walk_seconds.map_or(0, |seconds| {
            let step = (seconds / Self::STEP_SECONDS) as usize;
            Self::WALK_CYCLE[step % Self::WALK_CYCLE.len()]
        });
        &self.frames[self.facing as usize][frame]
    }

    fn animate(&mut self, movement: Vec3, delta_seconds: f32) {
        if let Some(facing) = Facing::from_movement(movement) {
            self.facing = facing;
            let cycle_seconds = Self::STEP_SECONDS * Self::WALK_CYCLE.len() as f32;
            self.walk_seconds =
                Some((self.walk_seconds.unwrap_or_default() + delta_seconds) % cycle_seconds);
        } else {
            self.walk_seconds = None;
        }
    }
}

#[derive(Component)]
struct HelpText;

/// Marks an axis-aligned solid cube, including cubes created by edit commands.
#[derive(Component)]
struct SolidBlock;

/// Stable file identifier for a block from the built-in scenery.
#[derive(Component)]
struct BuiltInBlock(u8);

/// Keeps the identity of a placed block when an undoable load recreates it.
#[derive(Component)]
struct PlacedBlock(Entity);

#[derive(Resource)]
struct SceneFile {
    path: PathBuf,
    status: String,
}

#[derive(Resource, Default)]
struct PlayMode {
    edit_pose: Option<HeroPose>,
    goal_reached: bool,
}

impl PlayMode {
    fn is_playing(&self) -> bool {
        self.edit_pose.is_some()
    }
}

struct HeroPose {
    transform: Transform,
    facing: Facing,
    walk_seconds: Option<f32>,
}

#[derive(Resource, Clone, Copy, PartialEq, Eq)]
struct ExplorationLayout {
    spawn: (i32, i32),
    goal: Option<(i32, i32)>,
}

impl Default for ExplorationLayout {
    fn default() -> Self {
        Self {
            spawn: DEFAULT_SPAWN,
            goal: None,
        }
    }
}

fn scene_point((x, z): (i32, i32)) -> Vec3 {
    Vec3::new(x as f32, 0.0, z as f32)
}

const DEFAULT_SPAWN: (i32, i32) = (0, 2);
const GOAL_RADIUS: f32 = 0.6;
const LEGACY_SCENE_HEADER: &str = "kamishibai-diorama 1";
const BLOCK_SCENE_HEADER: &str = "kamishibai-diorama 2";
const SCENE_HEADER: &str = "kamishibai-diorama 3";
const BLOCK_SIZE: f32 = 1.0;
const HERO_HALF_WIDTH: f32 = 0.25;
const HERO_HEIGHT: f32 = 1.5;

#[derive(Resource)]
struct BlockAssets {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

#[cfg(not(target_os = "android"))]
fn main() {
    run();
}

pub(crate) fn run() {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(ImagePlugin::default_nearest())
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Kamishibai - diorama".into(),
                    ..default()
                }),
                ..default()
            }),
        KamishibaiPlugin,
    ))
    .insert_resource(ClearColor(Color::srgb(0.55, 0.70, 0.85)))
    .insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.75, 0.80, 1.0),
        brightness: 300.0,
        ..default()
    })
    .insert_resource(SceneFile {
        path: "diorama.txt".into(),
        status: String::new(),
    })
    .insert_resource(ExplorationLayout {
        goal: Some((5, -1)),
        ..default()
    })
    .add_systems(Update, draw_exploration_points)
    .add_systems(Startup, setup)
    .add_systems(Update, update_help.after(move_hero).after(undo_redo));
    add_diorama_controls(&mut app);
    if cfg!(target_os = "android") {
        app.add_systems(
            Startup,
            (|mut commands: Commands| commands.queue(toggle_play)).after(setup),
        );
    } else {
        app.add_plugins((MeshPickingPlugin, editor::EditorPlugin))
            .add_systems(Update, editor::draw_selection);
    }
    app.run();
}

fn add_diorama_controls(app: &mut App) {
    app.init_resource::<PlayMode>()
        .init_resource::<ExplorationLayout>()
        .add_systems(
            Update,
            (
                play_mode_controls,
                move_hero,
                (
                    place_blocks,
                    exploration_controls,
                    scene_file_controls,
                    undo_redo,
                )
                    .chain()
                    .run_if(|mode: Res<PlayMode>| !mode.is_playing()),
            )
                .chain(),
        );
}

fn play_mode_controls(keys: Res<ButtonInput<KeyCode>>, mut commands: Commands) {
    if !cfg!(target_os = "android") && keys.just_pressed(KeyCode::F6) {
        commands.queue(toggle_play);
    }
}

fn toggle_play(world: &mut World) {
    let spawn = scene_point(world.resource::<ExplorationLayout>().spawn);
    world.resource_scope(|world, mut mode: Mut<PlayMode>| {
        let mut query =
            world.query::<(&mut Transform, &mut Hero, &MeshMaterial3d<StandardMaterial>)>();
        let Ok((mut transform, mut hero, material)) = query.single_mut(world) else {
            return;
        };
        let target_pose = if let Some(previous) = mode.edit_pose.take() {
            previous
        } else {
            mode.edit_pose = Some(HeroPose {
                transform: *transform,
                facing: hero.facing,
                walk_seconds: hero.walk_seconds,
            });
            HeroPose {
                transform: Transform::from_translation(spawn),
                facing: Facing::South,
                walk_seconds: None,
            }
        };
        mode.goal_reached = false;
        *transform = target_pose.transform;
        hero.facing = target_pose.facing;
        hero.walk_seconds = target_pose.walk_seconds;
        let material = material.0.clone();
        let frame = hero.frame().clone();
        if let Some(mut material) = world
            .resource_mut::<Assets<StandardMaterial>>()
            .get_mut(&material)
        {
            material.base_color_texture = Some(frame);
        }
    });
}

fn crosses_goal(goal: Vec3, start: Vec3, end: Vec3) -> bool {
    let closest = goal.clamp(start.min(end), start.max(end));
    closest.distance_squared(goal) <= GOAL_RADIUS * GOAL_RADIUS
}

fn draw_exploration_points(
    mode: Res<PlayMode>,
    layout: Res<ExplorationLayout>,
    mut gizmos: Gizmos,
) {
    let ring = |point, height| {
        Isometry3d::new(
            scene_point(point) + Vec3::Y * height,
            Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
        )
    };
    if !mode.is_playing() {
        gizmos.circle(
            ring(layout.spawn, 0.035),
            0.42,
            Color::srgb(0.45, 0.85, 1.0),
        );
    }
    if let Some(goal) = layout.goal {
        let color = Color::srgb(1.0, 0.8, 0.22);
        gizmos.circle(ring(goal, 0.035), GOAL_RADIUS, color);
        gizmos.line(scene_point(goal), scene_point(goal) + Vec3::Y * 0.9, color);
        gizmos.sphere(
            Isometry3d::from_translation(scene_point(goal) + Vec3::Y * 0.9),
            0.16,
            color,
        );
    }
}

struct SetExplorationLayout {
    label: &'static str,
    layout: ExplorationLayout,
}

impl EditCommand for SetExplorationLayout {
    fn label(&self) -> String {
        self.label.into()
    }

    fn apply(&mut self, world: &mut World) {
        std::mem::swap(
            &mut self.layout,
            &mut *world.resource_mut::<ExplorationLayout>(),
        );
    }

    fn undo(&mut self, world: &mut World) {
        self.apply(world);
    }
}

fn exploration_controls(
    keys: Res<ButtonInput<KeyCode>>,
    layout: Res<ExplorationLayout>,
    hero: Query<&Transform, With<Hero>>,
    mut commands: Commands,
) {
    let set_spawn = keys.just_pressed(KeyCode::F7);
    let set_goal = keys.just_pressed(KeyCode::F8);
    if !(set_spawn || set_goal) {
        return;
    }
    let Ok(hero) = hero.single() else {
        return;
    };
    let position = (
        hero.translation.x.round() as i32,
        hero.translation.z.round() as i32,
    );
    let mut next = *layout;
    if set_spawn {
        next.spawn = position;
    }
    if set_goal {
        next.goal = Some(position);
    }
    if next != *layout {
        commands.edit(SetExplorationLayout {
            layout: next,
            label: match (set_spawn, set_goal) {
                (true, true) => "Imposta partenza e obiettivo",
                (true, false) => "Imposta partenza",
                _ => "Imposta obiettivo",
            },
        });
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let matte = |color: Color| StandardMaterial {
        base_color: color,
        perceptual_roughness: 1.0,
        ..default()
    };

    // Ground.
    commands.spawn((
        Name::new("Ground"),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(24.0, 24.0))),
        MeshMaterial3d(materials.add(matte(Color::srgb(0.42, 0.62, 0.36)))),
    ));

    // A few blocks to give the scene some depth.
    let block = meshes.add(Cuboid::new(BLOCK_SIZE, BLOCK_SIZE, BLOCK_SIZE));
    let stone = materials.add(matte(Color::srgb(0.62, 0.60, 0.58)));
    let wood = materials.add(matte(Color::srgb(0.55, 0.38, 0.24)));
    for (id, x, y, z, material) in [
        (1, -4.0, 0.5, -3.0, &stone),
        (2, -3.0, 0.5, -3.0, &stone),
        (3, -3.0, 1.5, -3.0, &stone),
        (4, 3.0, 0.5, -1.0, &wood),
        (5, 3.0, 0.5, 0.0, &wood),
        (6, 5.0, 0.5, 3.0, &stone),
    ] {
        commands.spawn((
            Name::new("Block"),
            SolidBlock,
            BuiltInBlock(id),
            Mesh3d(block.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_xyz(x, y, z),
        ));
    }
    commands.insert_resource(BlockAssets {
        mesh: block,
        material: stone,
    });

    // Trees: billboard sprites, lit and casting shadows like 3D objects.
    let tree = images.add(image_from_art(&TREE));
    for (x, z) in [
        (-6.0, -6.0),
        (-1.5, -7.0),
        (6.0, -5.0),
        (-7.0, 2.0),
        (7.5, 1.0),
    ] {
        commands.spawn((
            Name::new("Tree"),
            pixel_sprite(
                tree.clone(),
                UVec2::new(16, 24),
                8.0,
                &mut meshes,
                &mut materials,
            ),
            Transform::from_xyz(x, 0.0, z),
        ));
    }

    // The hero.
    let hero = Hero::new(&mut images);
    let initial_frame = hero.frame().clone();
    commands.spawn((
        Name::new("Hero"),
        hero,
        CameraTarget,
        pixel_sprite(
            initial_frame,
            UVec2::new(16, 24),
            DEFAULT_PIXELS_PER_UNIT,
            &mut meshes,
            &mut materials,
        ),
        Transform::from_translation(scene_point(DEFAULT_SPAWN)),
    ));

    // Warm late-afternoon sun with soft shadows.
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(1.0, 0.92, 0.80),
            illuminance: 9_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-6.0, 10.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder {
            maximum_distance: 40.0,
            ..default()
        }
        .build(),
    ));

    // The diorama camera, with a bit of haze in the distance.
    commands.spawn((
        DioramaCamera::default().bundle(scene_point(DEFAULT_SPAWN)),
        DistanceFog {
            color: Color::srgb(0.55, 0.70, 0.85),
            falloff: FogFalloff::Linear {
                start: 22.0,
                end: 45.0,
            },
            ..default()
        },
    ));

    commands.spawn((
        HelpText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(16.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.0),
            left: Val::Px(12.0),
            ..default()
        },
    ));
}

#[derive(SystemParam)]
struct MovementInput<'w> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    touches: Res<'w, Touches>,
}

fn move_hero(
    time: Res<Time>,
    input: MovementInput,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut hero: Query<
        (&mut Transform, &mut Hero, &MeshMaterial3d<StandardMaterial>),
        Without<SolidBlock>,
    >,
    blocks: Query<&Transform, With<SolidBlock>>,
    layout: Res<ExplorationLayout>,
    mut mode: ResMut<PlayMode>,
) {
    let Ok((mut transform, mut hero, material)) = hero.single_mut() else {
        return;
    };
    let keys = &input.keys;
    let mut direction = Vec3::ZERO;
    if keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
        direction.z -= 1.0;
    }
    if keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
        direction.z += 1.0;
    }
    if keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
        direction.x -= 1.0;
    }
    if keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
        direction.x += 1.0;
    }
    if mode.is_playing()
        && let Some(touch) = input.touches.iter().min_by_key(|touch| touch.id())
    {
        let drag = touch.position() - touch.start_position();
        if drag.length_squared() >= 12.0_f32.powi(2) {
            direction = Vec3::new(drag.x, 0.0, drag.y);
        }
    }
    let previous_position = transform.translation;
    let speed = 4.0;
    let displacement = direction.normalize_or_zero() * speed * time.delta_secs();
    // Sweep each axis separately so diagonal movement can slide along a wall.
    transform.translation.x = sweep_axis(previous_position, displacement.x, 0, blocks.iter());
    let after_x = transform.translation;
    transform.translation.z = sweep_axis(after_x, displacement.z, 2, blocks.iter());

    if mode.is_playing()
        && !mode.goal_reached
        && let Some(goal) = layout.goal
    {
        let goal = scene_point(goal);
        if crosses_goal(goal, previous_position, after_x)
            || crosses_goal(goal, after_x, transform.translation)
        {
            mode.goal_reached = true;
        }
    }

    let previous_frame = hero.frame().clone();
    let movement = if transform.translation == previous_position {
        Vec3::ZERO
    } else {
        direction
    };
    hero.animate(movement, time.delta_secs());
    let frame = hero.frame();
    if *frame != previous_frame
        && let Some(mut material) = materials.get_mut(&material.0)
    {
        material.base_color_texture = Some(frame.clone());
    }
}

fn sweep_axis<'a>(
    position: Vec3,
    displacement: f32,
    axis: usize,
    blocks: impl Iterator<Item = &'a Transform>,
) -> f32 {
    let start = position[axis];
    if displacement == 0.0 {
        return start;
    }
    let sign = displacement.signum();
    let other_axis = 2 - axis;
    let half_block = BLOCK_SIZE / 2.0;
    let clearance = half_block + HERO_HALF_WIDTH;
    let mut end = ((start + displacement).clamp(-11.0, 11.0) - start) * sign;

    for block in blocks {
        let center = block.translation;
        if (position[other_axis] - center[other_axis]).abs() >= clearance
            || position.y >= center.y + half_block
            || position.y + HERO_HEIGHT <= center.y - half_block
        {
            continue;
        }

        let distance = (center[axis] - start) * sign;
        // Stop at the near face. If redo put a block around the hero,
        // allow movement away from its center so the hero can exit.
        if distance > 0.0 {
            end = end.min((distance - clearance).max(0.0));
        }
    }
    start + end * sign
}

/// Places a block in front of the hero, as an undoable command.
struct PlaceBlock {
    position: Vec3,
    id: Option<Entity>,
}

impl EditCommand for PlaceBlock {
    fn label(&self) -> String {
        format!(
            "Place block at ({:.0}, {:.0})",
            self.position.x, self.position.z
        )
    }

    fn apply(&mut self, world: &mut World) {
        let assets = world.resource::<BlockAssets>();
        let (mesh, material) = (assets.mesh.clone(), assets.material.clone());
        let mut entity = world.spawn((
            Name::new("Placed block"),
            SolidBlock,
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_translation(self.position),
        ));
        let id = *self.id.get_or_insert(entity.id());
        entity.insert(PlacedBlock(id));
    }

    fn undo(&mut self, world: &mut World) {
        let mut blocks = world.query::<(Entity, &PlacedBlock)>();
        if let Some((entity, _)) = blocks
            .iter(world)
            .find(|(_, block)| Some(block.0) == self.id)
        {
            world.despawn(entity);
        }
    }
}

fn place_blocks(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    hero: Query<(&Transform, &Hero)>,
) {
    if !keys.just_pressed(KeyCode::Space) {
        return;
    }
    let Ok((transform, hero)) = hero.single() else {
        return;
    };
    let position = (transform.translation + hero.facing.forward() * 1.5).round()
        + Vec3::Y * (BLOCK_SIZE / 2.0);
    commands.edit(PlaceBlock { position, id: None });
}

struct LoadScene {
    exploration: ExplorationLayout,
    built_in: BTreeMap<u8, (i32, i32)>,
    blocks: Vec<PlaceBlock>,
}

impl LoadScene {
    fn swap_scene(&mut self, world: &mut World) {
        std::mem::swap(
            &mut self.exploration,
            &mut *world.resource_mut::<ExplorationLayout>(),
        );
        let mut built_in = world.query::<(&BuiltInBlock, &mut Transform)>();
        for (block, mut transform) in built_in.iter_mut(world) {
            if let Some(coordinates) = self.built_in.get_mut(&block.0) {
                let previous = grid_coordinates(&transform);
                transform.translation.x = coordinates.0 as f32;
                transform.translation.z = coordinates.1 as f32;
                *coordinates = previous;
            }
        }

        let mut query = world.query::<(Entity, &PlacedBlock, &Transform)>();
        let current: Vec<_> = query
            .iter(world)
            .map(|(entity, block, transform)| {
                (
                    entity,
                    PlaceBlock {
                        id: Some(block.0),
                        position: transform.translation,
                    },
                )
            })
            .collect();
        let mut previous = Vec::with_capacity(current.len());
        for (entity, block) in current {
            world.despawn(entity);
            previous.push(block);
        }
        for block in &mut self.blocks {
            block.apply(world);
        }
        self.blocks = previous;
    }
}

impl EditCommand for LoadScene {
    fn label(&self) -> String {
        "Carica diorama".into()
    }

    fn apply(&mut self, world: &mut World) {
        self.swap_scene(world);
    }

    fn undo(&mut self, world: &mut World) {
        self.swap_scene(world);
    }
}

fn grid_coordinates(transform: &Transform) -> (i32, i32) {
    (
        transform.translation.x as i32,
        transform.translation.z as i32,
    )
}

fn save_scene(
    path: &Path,
    exploration: ExplorationLayout,
    built_in: BTreeMap<u8, (i32, i32)>,
    mut coordinates: Vec<(i32, i32)>,
) -> io::Result<()> {
    coordinates.sort_unstable();
    let temporary_path = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut temporary = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary_path)?;
    let write = (|| {
        writeln!(temporary, "{SCENE_HEADER}")?;
        let (x, z) = exploration.spawn;
        writeln!(temporary, "spawn {x} {z}")?;
        if let Some((x, z)) = exploration.goal {
            writeln!(temporary, "goal {x} {z}")?;
        }
        for (id, (x, z)) in built_in {
            writeln!(temporary, "base {id} {x} {z}")?;
        }
        for (x, z) in coordinates {
            writeln!(temporary, "placed {x} {z}")?;
        }
        temporary.sync_all()
    })();
    drop(temporary);
    let result = write.and_then(|()| fs::rename(&temporary_path, path));
    if result.is_err() {
        let _ = fs::remove_file(temporary_path);
    }
    result
}

fn load_scene(path: &Path, known_blocks: &[u8]) -> io::Result<LoadScene> {
    let content = fs::read_to_string(path)?;
    let mut lines = content.lines();
    let version = match lines.next() {
        Some(LEGACY_SCENE_HEADER) => 1,
        Some(BLOCK_SCENE_HEADER) => 2,
        Some(SCENE_HEADER) => 3,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "formato diorama sconosciuto",
            ));
        }
    };
    let mut spawn = None;
    let mut goal = None;
    let mut built_in = BTreeMap::new();
    let mut blocks = Vec::new();
    for (index, line) in lines.enumerate() {
        let invalid = |message| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("riga {}: {message}", index + 2),
            )
        };
        let mut fields = line.split_whitespace();
        let kind = if version == 1 {
            Some("placed")
        } else {
            fields.next()
        };
        let id = match kind {
            Some("placed") => None,
            Some("spawn" | "goal") if version == 3 => None,
            Some("base") => {
                let id = fields
                    .next()
                    .and_then(|field| field.parse::<u8>().ok())
                    .ok_or_else(|| invalid("identificativo del blocco di base non valido"))?;
                if !known_blocks.contains(&id) || built_in.contains_key(&id) {
                    return Err(invalid("blocco di base sconosciuto o duplicato"));
                }
                Some(id)
            }
            _ => return Err(invalid("tipo di blocco sconosciuto")),
        };
        let x = fields.next().and_then(|field| field.parse::<i32>().ok());
        let z = fields.next().and_then(|field| field.parse::<i32>().ok());
        let (Some(x), Some(z), None) = (x, z, fields.next()) else {
            return Err(invalid("servono due coordinate intere (X Z)"));
        };
        match kind {
            Some("spawn" | "goal") => {
                if !(-11..=11).contains(&x) || !(-11..=11).contains(&z) {
                    return Err(invalid("punto fuori dal diorama"));
                }
                let point = if kind == Some("spawn") {
                    &mut spawn
                } else {
                    &mut goal
                };
                if point.replace((x, z)).is_some() {
                    return Err(invalid("punto duplicato"));
                }
            }
            _ => {
                if let Some(id) = id {
                    built_in.insert(id, (x, z));
                } else {
                    blocks.push(PlaceBlock {
                        position: Vec3::new(x as f32, BLOCK_SIZE / 2.0, z as f32),
                        id: None,
                    });
                }
            }
        }
    }
    Ok(LoadScene {
        exploration: ExplorationLayout {
            spawn: spawn.unwrap_or(DEFAULT_SPAWN),
            goal,
        },
        built_in,
        blocks,
    })
}

fn scene_file_controls(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut file: ResMut<SceneFile>,
    blocks: Query<&Transform, With<PlacedBlock>>,
    built_in: Query<(&BuiltInBlock, &Transform)>,
    exploration: Res<ExplorationLayout>,
) {
    if keys.just_pressed(KeyCode::F5) {
        let base_coordinates = built_in
            .iter()
            .map(|(block, transform)| (block.0, grid_coordinates(transform)))
            .collect();
        let coordinates = blocks.iter().map(grid_coordinates).collect();
        file.status = match save_scene(&file.path, *exploration, base_coordinates, coordinates) {
            Ok(()) => format!("Salvato in {}", file.path.display()),
            Err(error) => format!("Salvataggio fallito ({}): {error}", file.path.display()),
        };
    }
    if keys.just_pressed(KeyCode::F9) {
        let known_blocks: Vec<_> = built_in.iter().map(|(block, _)| block.0).collect();
        file.status = match load_scene(&file.path, &known_blocks) {
            Ok(scene) => {
                commands.edit(scene);
                format!("Caricato da {}", file.path.display())
            }
            Err(error) => format!("Caricamento fallito ({}): {error}", file.path.display()),
        };
    }
}

fn undo_redo(mut commands: Commands, keys: Res<ButtonInput<KeyCode>>) {
    if keys.just_pressed(KeyCode::KeyZ) {
        commands.undo_edit();
    }
    if keys.just_pressed(KeyCode::KeyY) {
        commands.redo_edit();
    }
}

fn update_help(
    history: Res<EditHistory>,
    file: Res<SceneFile>,
    mode: Res<PlayMode>,
    mut text: Query<&mut Text, With<HelpText>>,
) {
    if !history.is_changed() && !file.is_changed() && !mode.is_changed() {
        return;
    }
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    if mode.is_playing() {
        let status = if mode.goal_reached {
            "Obiettivo raggiunto!"
        } else {
            "Play"
        };
        text.0 = if cfg!(target_os = "android") {
            format!("{status}\nTrascina e tieni premuto per camminare")
        } else {
            format!("{status}\nWASD / frecce: cammina\nF6: torna all’editor")
        };
        return;
    }
    let last = history
        .undo_labels()
        .last()
        .cloned()
        .unwrap_or_else(|| "-".into());
    text.0 = format!(
        "WASD / frecce: cammina\nSpazio: piazza un blocco\nZ: annulla   Y: ripristina\nF5: salva   F9: carica\nF7: imposta partenza   F8: imposta obiettivo\n\nUltimo comando: {last}\nAnnullabili: {}   Ripristinabili: {}\n{}",
        history.undo_labels().len(),
        history.redo_labels().len(),
        file.status,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_selects_cardinal_poses_with_horizontal_diagonal_priority() {
        for (movement, facing) in [
            (Vec3::Z, Facing::South),
            (Vec3::NEG_Z, Facing::North),
            (Vec3::X, Facing::East),
            (Vec3::NEG_X, Facing::West),
            (Vec3::X + Vec3::NEG_Z, Facing::East),
            (Vec3::NEG_X + Vec3::Z, Facing::West),
        ] {
            assert_eq!(Facing::from_movement(movement), Some(facing));
        }
        assert_eq!(Facing::from_movement(Vec3::ZERO), None);
    }

    #[test]
    fn walking_cycles_and_stopping_keeps_the_last_facing() {
        let mut hero = Hero::new(&mut Assets::default());
        let north = Facing::North as usize;
        assert_eq!(hero.frame(), &hero.frames[Facing::South as usize][0]);

        hero.animate(Vec3::NEG_Z, Hero::STEP_SECONDS * 0.5);
        assert_eq!(hero.frame(), &hero.frames[north][1]);
        hero.animate(Vec3::NEG_Z, Hero::STEP_SECONDS * 2.0);
        assert_eq!(hero.frame(), &hero.frames[north][2]);
        hero.animate(Vec3::NEG_Z, Hero::STEP_SECONDS * 2.0);
        assert_eq!(hero.frame(), &hero.frames[north][1]);

        hero.animate(Vec3::ZERO, Hero::STEP_SECONDS);
        assert_eq!(hero.facing, Facing::North);
        assert_eq!(hero.frame(), &hero.frames[north][0]);
    }

    #[test]
    fn wasd_updates_the_rendered_walk_frames_in_all_four_directions() {
        use std::time::Duration;

        let hero = Hero::new(&mut Assets::default());
        let frames = hero.frames.clone();
        let mut materials = Assets::<StandardMaterial>::default();
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(hero.frame().clone()),
            ..default()
        });
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_secs_f32(Hero::STEP_SECONDS * 0.5));

        let mut app = App::new();
        app.insert_resource(time)
            .insert_resource(materials)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Touches>()
            .init_resource::<ExplorationLayout>()
            .init_resource::<PlayMode>()
            .add_systems(Update, move_hero);
        let entity = app
            .world_mut()
            .spawn((Transform::default(), hero, MeshMaterial3d(material.clone())))
            .id();

        let assert_frame = |app: &App, facing: Facing, frame: usize| {
            let materials = app.world().resource::<Assets<StandardMaterial>>();
            let texture = materials
                .get(&material)
                .unwrap()
                .base_color_texture
                .as_ref();
            assert_eq!(texture, Some(&frames[facing as usize][frame]));
        };
        for (key, facing) in [
            (KeyCode::KeyW, Facing::North),
            (KeyCode::KeyS, Facing::South),
            (KeyCode::KeyD, Facing::East),
            (KeyCode::KeyA, Facing::West),
        ] {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            assert_frame(&app, facing, 1);
            for _ in 0..4 {
                app.update();
            }
            assert_frame(&app, facing, 2);

            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(key);
            app.update();
            assert_frame(&app, facing, 0);
            assert_eq!(app.world().get::<Hero>(entity).unwrap().facing, facing);
        }
    }

    #[test]
    fn movement_stops_at_a_block_and_slides_along_its_face() {
        let block = Transform::from_xyz(2.0, BLOCK_SIZE / 2.0, 0.0);
        let mut position = Vec3::ZERO;
        position.x = sweep_axis(position, 4.0, 0, [&block].into_iter());
        assert_eq!(position.x, 1.25);
        position.z = sweep_axis(position, 1.0, 2, [&block].into_iter());
        assert_eq!(position.z, 1.0);
        assert_eq!(sweep_axis(position, 4.0, 0, [&block].into_iter()), 5.25);
        assert_eq!(
            sweep_axis(Vec3::new(4.0, 0.0, 0.0), -4.0, 0, [&block].into_iter()),
            2.75
        );
    }

    pub(super) fn block_test_app(path: PathBuf) -> (App, Entity) {
        use std::time::Duration;

        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_secs(1));
        let mut app = App::new();
        app.insert_resource(time)
            .add_message::<PointerClick>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Touches>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<EditHistory>()
            .insert_resource(BlockAssets {
                mesh: Handle::default(),
                material: Handle::default(),
            })
            .insert_resource(SceneFile {
                path,
                status: String::new(),
            });
        add_diorama_controls(&mut app);
        let hero = app
            .world_mut()
            .spawn((
                Transform::default(),
                Hero::new(&mut Assets::default()),
                MeshMaterial3d::<StandardMaterial>(Handle::default()),
            ))
            .id();
        (app, hero)
    }

    pub(super) fn press(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(key);
        app.update();
    }

    #[test]
    fn touch_drag_moves_the_hero_until_collision_and_stops_on_release() {
        use bevy::input::touch::{TouchInput, TouchPhase, touch_screen_input_system};

        let (mut app, hero) = block_test_app(PathBuf::new());
        app.add_message::<TouchInput>()
            .add_systems(PreUpdate, touch_screen_input_system);
        app.world_mut()
            .spawn((SolidBlock, Transform::from_xyz(0.0, 0.5, 4.0)));
        press(&mut app, KeyCode::F6);
        let origin = Vec2::new(100.0, 100.0);
        let touch = |app: &mut App, phase, position| {
            app.world_mut().write_message(TouchInput {
                phase,
                position,
                window: Entity::PLACEHOLDER,
                force: None,
                id: 0,
            });
            press(app, KeyCode::F1);
        };
        let position = |app: &App| app.world().get::<Transform>(hero).unwrap().translation;
        touch(&mut app, TouchPhase::Started, origin);
        touch(&mut app, TouchPhase::Moved, origin + Vec2::Y * 4.0);
        assert_eq!(position(&app), scene_point(DEFAULT_SPAWN));
        touch(&mut app, TouchPhase::Moved, origin + Vec2::Y * 50.0);
        assert_eq!(position(&app).z, 3.25);
        press(&mut app, KeyCode::F1);
        assert_eq!(position(&app).z, 3.25);
        touch(&mut app, TouchPhase::Moved, origin + Vec2::X * 50.0);
        assert_eq!(position(&app).x, 4.0);
        touch(&mut app, TouchPhase::Ended, origin + Vec2::X * 50.0);
        press(&mut app, KeyCode::F1);
        assert_eq!(position(&app), Vec3::new(4.0, 0.0, 3.25));
    }

    #[test]
    fn space_undo_and_redo_update_collision_with_the_block() {
        let (mut app, hero) = block_test_app(PathBuf::new());
        let hero_z = |app: &App| app.world().get::<Transform>(hero).unwrap().translation.z;

        press(&mut app, KeyCode::Space);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(hero_z(&app), 1.25);

        press(&mut app, KeyCode::KeyZ);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(hero_z(&app), 5.25);

        press(&mut app, KeyCode::KeyY);
        press(&mut app, KeyCode::KeyW);
        assert_eq!(hero_z(&app), 2.75);

        // Restore the block while the hero occupies its former position.
        press(&mut app, KeyCode::KeyZ);
        app.world_mut()
            .get_mut::<Transform>(hero)
            .unwrap()
            .translation
            .z = 2.0;
        press(&mut app, KeyCode::KeyY);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(hero_z(&app), 6.0);
        press(&mut app, KeyCode::KeyW);
        assert_eq!(hero_z(&app), 2.75);
    }

    #[test]
    fn exploration_route_survives_reopen_and_completes_after_walking_around_a_block() {
        let path =
            std::env::temp_dir().join(format!("kamishibai-exploration-{}.txt", std::process::id()));
        let (mut original, hero) = block_test_app(path.clone());
        press(&mut original, KeyCode::F7);
        press(&mut original, KeyCode::Space);
        original
            .world_mut()
            .get_mut::<Transform>(hero)
            .unwrap()
            .translation = Vec3::Z * 4.0;
        press(&mut original, KeyCode::F8);
        press(&mut original, KeyCode::KeyZ);
        assert!(
            original
                .world()
                .resource::<ExplorationLayout>()
                .goal
                .is_none()
        );
        press(&mut original, KeyCode::KeyY);
        press(&mut original, KeyCode::F5);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{SCENE_HEADER}\nspawn 0 0\ngoal 0 4\nplaced 0 2\n")
        );
        drop(original);

        let (mut reopened, hero) = block_test_app(path.clone());
        reopened.add_systems(Update, update_help.after(move_hero).after(undo_redo));
        let hud = reopened.world_mut().spawn((HelpText, Text::new(""))).id();
        let layout = ExplorationLayout {
            spawn: (0, 0),
            goal: Some((0, 4)),
        };
        press(&mut reopened, KeyCode::F9);
        assert!(*reopened.world().resource::<ExplorationLayout>() == layout);
        let edit_position = Vec3::X * 2.0;
        reopened
            .world_mut()
            .get_mut::<Transform>(hero)
            .unwrap()
            .translation = edit_position;
        press(&mut reopened, KeyCode::F6);
        assert_eq!(
            reopened.world().get::<Transform>(hero).unwrap().translation,
            Vec3::ZERO
        );
        press(&mut reopened, KeyCode::KeyS);
        assert_eq!(
            reopened
                .world()
                .get::<Transform>(hero)
                .unwrap()
                .translation
                .z,
            1.25
        );
        assert!(!reopened.world().resource::<PlayMode>().goal_reached);
        for key in [KeyCode::KeyD, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyW] {
            press(&mut reopened, key);
        }
        assert!(reopened.world().resource::<PlayMode>().goal_reached);
        assert!(
            reopened
                .world()
                .get::<Text>(hud)
                .unwrap()
                .0
                .contains("Obiettivo raggiunto")
        );
        press(&mut reopened, KeyCode::F6);
        assert!(!reopened.world().resource::<PlayMode>().goal_reached);
        assert_eq!(
            reopened.world().get::<Transform>(hero).unwrap().translation,
            edit_position
        );
        assert!(*reopened.world().resource::<ExplorationLayout>() == layout);

        fs::write(&path, format!("{BLOCK_SCENE_HEADER}\nplaced 0 2\n")).unwrap();
        press(&mut reopened, KeyCode::F9);
        assert!(*reopened.world().resource::<ExplorationLayout>() == ExplorationLayout::default());
        press(&mut reopened, KeyCode::F6);
        assert_eq!(
            reopened.world().get::<Transform>(hero).unwrap().translation,
            scene_point(DEFAULT_SPAWN)
        );
        assert!(!reopened.world().resource::<PlayMode>().goal_reached);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn saved_block_collides_after_reopening_and_load_is_undoable() {
        let path = std::env::temp_dir().join(format!("kamishibai-test-{}.txt", std::process::id()));
        let (mut original, _) = block_test_app(path.clone());
        press(&mut original, KeyCode::Space);
        press(&mut original, KeyCode::F5);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{SCENE_HEADER}\nspawn 0 2\nplaced 0 2\n")
        );
        drop(original);

        let (mut reopened, hero) = block_test_app(path.clone());
        // Create a different block before loading to exercise the edit history.
        press(&mut reopened, KeyCode::KeyD);
        press(&mut reopened, KeyCode::Space);
        reopened
            .world_mut()
            .get_mut::<Transform>(hero)
            .unwrap()
            .translation = Vec3::ZERO;
        press(&mut reopened, KeyCode::F9);
        press(&mut reopened, KeyCode::KeyS);
        assert_eq!(
            reopened
                .world()
                .get::<Transform>(hero)
                .unwrap()
                .translation
                .z,
            1.25
        );

        // A bad file must leave the world and history intact.
        fs::write(&path, format!("{SCENE_HEADER}\nplaced 1 2\nerrore\n")).unwrap();
        press(&mut reopened, KeyCode::F9);
        assert!(
            reopened
                .world()
                .resource::<SceneFile>()
                .status
                .contains("riga 3")
        );
        let placed_blocks = |app: &mut App| {
            let world = app.world_mut();
            world
                .query_filtered::<&Transform, With<PlacedBlock>>()
                .iter(world)
                .map(|block| block.translation)
                .collect::<Vec<_>>()
        };
        assert_eq!(placed_blocks(&mut reopened), vec![Vec3::new(0.0, 0.5, 2.0)]);
        press(&mut reopened, KeyCode::KeyZ);
        assert_eq!(placed_blocks(&mut reopened), vec![Vec3::new(6.0, 0.5, 0.0)]);
        press(&mut reopened, KeyCode::KeyZ);
        assert!(placed_blocks(&mut reopened).is_empty());
        press(&mut reopened, KeyCode::KeyY);
        press(&mut reopened, KeyCode::KeyY);
        assert_eq!(placed_blocks(&mut reopened), vec![Vec3::new(0.0, 0.5, 2.0)]);
        fs::remove_file(path).unwrap();
    }
}
