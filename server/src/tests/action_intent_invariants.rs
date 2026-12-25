use movement::Movable;

use crate::tests::action_harness::*;

#[test]
fn older_walk_does_not_cancel_newer_attack() {
    let world = world(&[], Some((12, 10)));
    let id = add_char(&world, 10, 10);
    give_attack(&world, id, T0 + 5);

    request_walk(&world, id, T0, 30, 10);
    move_tick(&world, T0 + 10);

    assert!(with(&world, id, |c| c.is_attacking() && !c.is_moving()));
    assert!(player_moves(&world).is_empty());
}

#[test]
fn older_walk_does_not_cancel_newer_pending_skill() {
    let world = world(&[], Some((25, 10)));
    let id = add_char(&world, 10, 10);
    give_pending_skill(&world, id, T0 + 5);

    request_walk(&world, id, T0, 30, 10);
    move_tick(&world, T0 + 10);

    assert!(with(&world, id, |c| c.has_pending_skill() && !c.is_moving()));
    assert!(player_moves(&world).is_empty());
}

#[test]
fn newer_walk_cancels_attack() {
    let world = world(&[], Some((12, 10)));
    let id = add_char(&world, 10, 10);
    give_attack(&world, id, T0);

    request_walk(&world, id, T0 + 5, 30, 10);
    move_tick(&world, T0 + 10);

    assert!(with(&world, id, |c| !c.is_attacking() && c.is_moving()));
    assert_eq!(player_moves(&world).len(), 1);
}
