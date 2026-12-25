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

#[test]
fn walk_wins_tie_with_attack_in_both_orders() {
    let walk_first = world(&[], Some((12, 10)));
    let id = add_char(&walk_first, 10, 10);
    with(&walk_first, id, |c| c.timing.set_last_move_request_tick(T0));
    with(&walk_first, id, |c| {
        walk_first.ctx.server.character_service().handle_attack_request(
            c,
            crate::server::model::events::game_event::CharacterAttack {
                char_id: id,
                target_id: MOB_ID,
                repeat: true,
                requested_at: T0,
            },
        )
    });
    assert!(with(&walk_first, id, |c| !c.is_attacking()));

    let attack_first = world(&[], Some((12, 10)));
    let id = add_char(&attack_first, 10, 10);
    give_attack(&attack_first, id, T0);
    request_walk(&attack_first, id, T0, 30, 10);
    move_tick(&attack_first, T0 + 10);
    assert!(with(&attack_first, id, |c| !c.is_attacking() && c.is_moving()));
}
