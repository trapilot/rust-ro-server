use movement::Movable;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use crate::server::model::action::Damage;
use crate::server::model::events::game_event::CharacterAttack;
use crate::server::state::character::CharacterAction;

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

const SEQUENCES: u64 = 1000;
const OPERATIONS_PER_SEQUENCE: usize = 14;

fn fresh_character(world: &World) {
    let mut character = crate::tests::common::character_helper::create_character();
    character.x = 10;
    character.y = 10;
    character.status.set_hp(100);
    let mut state = world.ctx.server.state_mut();
    state.characters_mut().insert(CHAR_ID, character);
}

fn assert_state_invariants(world: &World, seed: u64, step: usize) {
    with(world, CHAR_ID, |c| {
        let context = format!("seed {seed} step {step} action {:?}", c.action);
        assert!(
            !(c.is_moving() && (c.is_sitting() || c.is_dead())),
            "moving while sitting or dead: {context}"
        );
        assert_eq!(
            matches!(c.action, CharacterAction::Attacking { .. }),
            c.attack.is_some(),
            "attack state out of sync: {context}"
        );
    });
}

fn run_sequence(world: &World, seed: u64) {
    let mut rng = StdRng::seed_from_u64(seed);
    fresh_character(world);
    let mut now = T0 + seed as u128 * 100_000;
    let mut newest_walk_at = 0u128;
    for step in 0..OPERATIONS_PER_SEQUENCE {
        let requested_at = (now + rng.gen_range(0..30)).saturating_sub(rng.gen_range(0..30));
        match rng.gen_range(0..7) {
            0 | 1 => {
                let (x, y) = (rng.gen_range(5..60u16), rng.gen_range(5..60u16));
                with(world, CHAR_ID, |c| {
                    if c.accepts_move_request() {
                        c.timing.set_last_move_request_tick(requested_at);
                    }
                });
                if with(world, CHAR_ID, |c| c.accepts_move_request()) {
                    newest_walk_at = newest_walk_at.max(requested_at);
                    request_walk(world, CHAR_ID, requested_at, x, y);
                }
            }
            2 | 3 => with(world, CHAR_ID, |c| {
                world.ctx.server.character_service().handle_attack_request(
                    c,
                    CharacterAttack {
                        char_id: CHAR_ID,
                        target_id: MOB_ID,
                        repeat: rng.gen_bool(0.5),
                        requested_at,
                    },
                )
            }),
            4 => with(world, CHAR_ID, |c| world.ctx.server.character_service().sit(c, now)),
            5 => with(world, CHAR_ID, |c| world.ctx.server.character_service().stand(c)),
            _ => {
                let damage = Damage {
                    target_id: CHAR_ID,
                    attacker_id: MOB_ID,
                    damage: rng.gen_range(0..3),
                    attacked_at: now,
                    damage_motion: 288,
                };
                with(world, CHAR_ID, |c| {
                    world.ctx.server.character_service().flinch_on_damage(c, &damage, now);
                    c.status.set_hp(100);
                });
            }
        }
        for _ in 0..rng.gen_range(0..4) {
            now += 20;
            if rng.gen_bool(0.5) {
                game_tick(world, now);
            }
            move_tick(world, now);
            assert_state_invariants(world, seed, step);
        }
        assert_state_invariants(world, seed, step);
    }
    now += 5_000;
    for _ in 0..3 {
        now += 20;
        move_tick(world, now);
    }
    assert_state_invariants(world, seed, OPERATIONS_PER_SEQUENCE);
    with(world, CHAR_ID, |c| {
        if c.is_attacking() {
            assert!(
                c.attack().requested_at > newest_walk_at,
                "seed {seed}: attack requested at {} survived walk requested at {newest_walk_at}",
                c.attack().requested_at
            );
        }
    });
}

#[test]
fn action_intent_invariants_hold_under_random_interleaving() {
    let world = world(&[], Some((40, 10)));
    fresh_character(&world);
    for seed in 0..SEQUENCES {
        run_sequence(&world, seed);
    }
}
