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
