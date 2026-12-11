use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, observe};
use kamishibai::prelude::{CommandsEditExt, EditCommand};

use super::{PlacedBlock, SolidBlock};

pub(super) struct EditorPlugin;

impl Plugin for EditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EditorState>()
            .add_systems(Startup, setup)
            .add_systems(PostUpdate, refresh_editor);
    }
}

const ROWS_PER_PAGE: usize = 6;
const PANEL: Color = Color::srgb(0.10, 0.13, 0.16);
const BUTTON: Color = Color::srgb(0.18, 0.23, 0.28);
const SELECTED: Color = Color::srgb(0.19, 0.36, 0.47);

#[derive(Resource, Default)]
struct EditorState {
    selected: Option<Entity>,
    page: usize,
}

#[derive(Component, Default, PartialEq, Eq)]
struct HierarchyPage {
    rows: Vec<(Entity, bool)>,
    page: usize,
    page_count: usize,
    selected: Option<Entity>,
}

#[derive(Component, Clone, Copy)]
enum EditorAction {
    Select(Entity),
    Page(usize),
    Move(Vec3),
}

#[derive(Component)]
struct InspectorPosition;

#[derive(Component)]
struct InspectorControls;

fn setup(mut commands: Commands) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(12),
                right: px(12),
                width: px(258),
                padding: UiRect::all(px(14)),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(PANEL),
        ))
        .with_children(|panel| {
            panel.spawn(label("Gerarchia", 18.0));
            panel.spawn((
                HierarchyPage::default(),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    ..default()
                },
            ));
            panel.spawn(label("Inspector", 18.0));
            panel.spawn((InspectorPosition, label("Seleziona un blocco", 14.0)));
            panel
                .spawn((
                    InspectorControls,
                    Visibility::Hidden,
                    Node {
                        column_gap: px(4),
                        ..default()
                    },
                ))
                .with_children(|controls| {
                    for (title, offset) in [
                        ("X −", Vec3::NEG_X),
                        ("X +", Vec3::X),
                        ("Z −", Vec3::NEG_Z),
                        ("Z +", Vec3::Z),
                    ] {
                        controls
                            .spawn(button(EditorAction::Move(offset), BUTTON))
                            .with_child(label(title, 14.0));
                    }
                });
        });
}

fn label(value: impl Into<String>, size: f32) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        Pickable::IGNORE,
    )
}

fn button(action: EditorAction, background: Color) -> impl Bundle {
    (
        Button,
        action,
        observe(activate),
        Node {
            min_height: px(28),
            padding: UiRect::horizontal(px(9)),
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        BackgroundColor(background),
    )
}

fn block_id(entity: Entity, placed: Option<&PlacedBlock>) -> Entity {
    placed.map_or(entity, |block| block.0)
}

fn activate(
    event: On<Activate>,
    actions: Query<&EditorAction>,
    blocks: Query<(Entity, Option<&PlacedBlock>, &Transform), With<SolidBlock>>,
    mut state: ResMut<EditorState>,
    mut commands: Commands,
) {
    let Ok(action) = actions.get(event.entity) else {
        return;
    };
    match *action {
        EditorAction::Select(id) => state.selected = Some(id),
        EditorAction::Page(page) => state.page = page,
        EditorAction::Move(offset) => {
            if let Some(id) = state.selected
                && let Some((_, _, transform)) = blocks
                    .iter()
                    .find(|(entity, placed, _)| block_id(*entity, *placed) == id)
            {
                commands.edit(MoveBlock {
                    id,
                    before: transform.translation,
                    after: transform.translation + offset,
                });
            }
        }
    }
}

fn refresh_editor(
    mut commands: Commands,
    mut state: ResMut<EditorState>,
    blocks: Query<(Entity, Option<&PlacedBlock>, &Transform), With<SolidBlock>>,
    mut hierarchy: Query<(Entity, &mut HierarchyPage)>,
    mut position: Query<&mut Text, With<InspectorPosition>>,
    mut controls: Query<&mut Visibility, With<InspectorControls>>,
) {
    let Ok((list, mut displayed)) = hierarchy.single_mut() else {
        return;
    };
    let mut rows = Vec::new();
    let mut selected_position = None;
    for (entity, placed, transform) in &blocks {
        let id = block_id(entity, placed);
        rows.push((id, placed.is_some()));
        if state.selected == Some(id) {
            selected_position = Some(transform.translation);
        }
    }
    if selected_position.is_none() && state.selected.is_some() {
        state.selected = None;
    }
    if let (Ok(mut text), Ok(mut visible)) = (position.single_mut(), controls.single_mut()) {
        let (caption, visibility) = selected_position.map_or_else(
            || ("Seleziona un blocco".into(), Visibility::Hidden),
            |p| {
                (
                    format!("X {:.0}    Y {:.1}    Z {:.0}", p.x, p.y, p.z),
                    Visibility::Inherited,
                )
            },
        );
        text.set_if_neq(Text::new(caption));
        visible.set_if_neq(visibility);
    }

    rows.sort_unstable_by_key(|(id, placed)| (*placed, id.index()));
    let page_count = rows.len().div_ceil(ROWS_PER_PAGE).max(1);
    if state.page >= page_count {
        state.page = page_count - 1;
    }
    let first = state.page * ROWS_PER_PAGE;
    let page = HierarchyPage {
        rows: rows.into_iter().skip(first).take(ROWS_PER_PAGE).collect(),
        page: state.page,
        page_count,
        selected: state.selected,
    };
    if *displayed != page {
        rebuild_hierarchy(&mut commands, list, &page);
        *displayed = page;
    }
}

fn rebuild_hierarchy(commands: &mut Commands, list: Entity, page: &HierarchyPage) {
    commands
        .entity(list)
        .despawn_children()
        .with_children(|list| {
            for (index, &(id, placed)) in page.rows.iter().enumerate() {
                let category = if placed { "Piazzato" } else { "Blocco" };
                let number = page.page * ROWS_PER_PAGE + index + 1;
                let background = if page.selected == Some(id) {
                    SELECTED
                } else {
                    BUTTON
                };
                list.spawn(button(EditorAction::Select(id), background))
                    .with_child(label(format!("{category} {number}"), 14.0));
            }
            if page.page_count > 1 {
                list.spawn(Node {
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    ..default()
                })
                .with_children(|pages| {
                    if page.page > 0 {
                        pages
                            .spawn(button(EditorAction::Page(page.page - 1), BUTTON))
                            .with_child(label("‹", 16.0));
                    }
                    pages.spawn(label(
                        format!("{} / {}", page.page + 1, page.page_count),
                        14.0,
                    ));
                    if page.page + 1 < page.page_count {
                        pages
                            .spawn(button(EditorAction::Page(page.page + 1), BUTTON))
                            .with_child(label("›", 16.0));
                    }
                });
            }
        });
}

struct MoveBlock {
    id: Entity,
    before: Vec3,
    after: Vec3,
}

impl MoveBlock {
    fn set_position(&self, world: &mut World, position: Vec3) {
        let mut blocks = world
            .query_filtered::<(Entity, Option<&PlacedBlock>, &mut Transform), With<SolidBlock>>();
        if let Some((_, _, mut transform)) = blocks
            .iter_mut(world)
            .find(|(entity, placed, _)| block_id(*entity, *placed) == self.id)
        {
            transform.translation = position;
        }
    }
}

impl EditCommand for MoveBlock {
    fn label(&self) -> String {
        format!("Sposta blocco a ({:.0}, {:.0})", self.after.x, self.after.z)
    }

    fn apply(&mut self, world: &mut World) {
        self.set_position(world, self.after);
    }

    fn undo(&mut self, world: &mut World) {
        self.set_position(world, self.before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{block_test_app, press};

    fn walk(app: &mut App, hero: Entity, x: f32) -> f32 {
        app.world_mut()
            .get_mut::<Transform>(hero)
            .unwrap()
            .translation = Vec3::new(x, 0.0, 0.0);
        press(app, KeyCode::KeyS);
        app.world().get::<Transform>(hero).unwrap().translation.z
    }

    fn move_selected_block_east(app: &mut App) {
        let click = |app: &mut App, matches: fn(&EditorAction) -> bool| {
            let world = app.world_mut();
            let entity = world
                .query::<(Entity, &EditorAction)>()
                .iter(world)
                .find(|(_, action)| matches(action))
                .unwrap()
                .0;
            world.trigger(Activate { entity });
            world.flush();
            press(app, KeyCode::F1);
        };
        click(app, |action| matches!(action, EditorAction::Select(_)));
        click(
            app,
            |action| matches!(action, EditorAction::Move(offset) if *offset == Vec3::X),
        );
    }

    #[test]
    fn inspector_moves_block_collision_and_undo_redo_follow() {
        for placed in [false, true] {
            let (mut app, hero) = block_test_app(default());
            app.add_plugins(EditorPlugin);
            if placed {
                press(&mut app, KeyCode::Space);
            } else {
                app.world_mut()
                    .spawn((SolidBlock, Transform::from_xyz(0.0, 0.5, 2.0)));
                app.update();
            }

            assert_eq!(walk(&mut app, hero, 0.0), 1.25);

            move_selected_block_east(&mut app);
            assert_eq!(walk(&mut app, hero, 0.0), 4.0);
            assert_eq!(walk(&mut app, hero, 1.0), 1.25);

            press(&mut app, KeyCode::KeyZ);
            assert_eq!(walk(&mut app, hero, 0.0), 1.25);
            assert_eq!(walk(&mut app, hero, 1.0), 4.0);
            press(&mut app, KeyCode::KeyY);
            assert_eq!(walk(&mut app, hero, 0.0), 4.0);
            assert_eq!(walk(&mut app, hero, 1.0), 1.25);
        }
    }

    #[test]
    fn built_in_block_keeps_its_edited_collision_after_reopening() {
        use crate::{BuiltInBlock, LEGACY_SCENE_HEADER, SCENE_HEADER};
        use std::fs;

        let path =
            std::env::temp_dir().join(format!("kamishibai-built-in-{}.txt", std::process::id()));
        let spawn_base = |app: &mut App| {
            app.world_mut().spawn((
                BuiltInBlock(1),
                SolidBlock,
                Transform::from_xyz(0.0, 0.5, 2.0),
            ));
        };
        let (mut original, _) = block_test_app(path.clone());
        original.add_plugins(EditorPlugin);
        spawn_base(&mut original);
        original.update();
        move_selected_block_east(&mut original);
        press(&mut original, KeyCode::F5);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{SCENE_HEADER}\nbase 1 1 2\n")
        );
        drop(original);

        let (mut reopened, hero) = block_test_app(path.clone());
        spawn_base(&mut reopened);
        assert_eq!(walk(&mut reopened, hero, 0.0), 1.25);
        press(&mut reopened, KeyCode::F9);
        assert_eq!(walk(&mut reopened, hero, 0.0), 4.0);
        assert_eq!(walk(&mut reopened, hero, 1.0), 1.25);

        press(&mut reopened, KeyCode::KeyZ);
        assert_eq!(walk(&mut reopened, hero, 0.0), 1.25);
        press(&mut reopened, KeyCode::KeyY);
        assert_eq!(walk(&mut reopened, hero, 1.0), 1.25);

        fs::write(&path, format!("{LEGACY_SCENE_HEADER}\n-1 2\n")).unwrap();
        press(&mut reopened, KeyCode::F9);
        assert_eq!(walk(&mut reopened, hero, -1.0), 1.25);
        assert_eq!(walk(&mut reopened, hero, 1.0), 1.25);
        fs::remove_file(path).unwrap();
    }
}
