#[cfg(not(feature = "integration_tests"))]
mod unit {
    use std::sync::Arc;
    use std::sync::mpsc::sync_channel;

    use MentorshipAction::{AskMentor, Leave, List, TakeDisciple, Transfer as TransferPower};
    use models::enums::EnumWithNumberValue;
    use models::enums::class::JobName;
    use models::enums::element::Element;
    use models::enums::skill_enums::SkillEnum;
    use models::enums::status::StatusEffect;
    use movement::Movement;
    use movement::position::Position;
    use packets::packets::{
        PacketCzMentorship, PacketCzMentorshipReply, PacketCzPosture, PacketZcMentorshipInvite, PacketZcMentorshipList,
        PacketZcMentorshipResult, PacketZcPosture,
    };

    use crate::server::Server;
    use crate::server::model::action::Damage;
    use crate::server::model::events::client_notification::{AreaNotificationRangeType, Notification};
    use crate::server::model::events::game_event::{
        CharacterApplyStatusEffect, CharacterAttack, CharacterMentorshipReply, CharacterMentorshipRequest, CharacterMovement,
        CharacterSetMount, CharacterSetPosture, CharacterUseSkill, GameEvent,
    };
    use crate::server::model::events::persistence_event::{PersistenceEvent, SaveMentorship, SaveMentorshipUsage};
    use crate::server::model::fov_grid::FovGrid;
    use crate::server::model::map_instance::MapInstanceKey;
    use crate::server::model::map_item::ToMapItem;
    use crate::server::model::mentorship::{DailyUsage, Mentorship, MentorshipAction, Mentorships, Transfer};
    use crate::server::model::move_mode::Posture;
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::request_handler::mentorship::{mentorship_event, mentorship_reply_event};
    use crate::server::request_handler::movement::posture_event;
    use crate::server::service::character::character_service::CharacterService;
    use crate::server::service::character::skill_tree_service::SkillTreeService;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::status_service::StatusService;
    use crate::server::state::character::Character;
    use crate::tests::common::assert_helper::parse_packet;
    use crate::tests::common::mocked_repository::MockedRepository;
    use crate::tests::status_effect_test::{CHAR_ID, MOB_ID, T, World, application, idle_character};

    const MENTOR: u32 = CHAR_ID;
    const PUPIL: u32 = CHAR_ID + 1;
    const THIRD: u32 = CHAR_ID + 2;
    const INTERVAL: u128 = 1000;
    const MIDNIGHT_UTC7: u128 = 86_400_000 - 7 * 3_600_000;

    type Member = (u32, u8, u16, u8, String);

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Invite { action: u8, inviter: u32, name: String },
        Result(u8, String),
        List(Vec<Member>),
        Posture { aid: u32, posture: u8 },
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum To {
        Char(u32),
        Area(u16, u16),
    }

    fn text(name: &[char]) -> String {
        name.iter().take_while(|c| **c != '\0').collect()
    }

    fn collect(notifications: &[Notification]) -> Vec<(To, Msg)> {
        let packetver = GlobalConfigService::instance().packetver();
        let mut out = vec![];
        for notification in notifications {
            let (to, bytes) = match notification {
                Notification::Area(area) => {
                    let AreaNotificationRangeType::Fov { x, y, .. } = area.range_type else {
                        continue;
                    };
                    (To::Area(x, y), area.serialized_packet())
                }
                Notification::Char(char) => (To::Char(char.char_id()), char.serialized_packet()),
            };
            for packet in parse_packet(bytes, packetver) {
                let packet = packet.as_any();
                let message = if let Some(p) = packet.downcast_ref::<PacketZcMentorshipInvite>() {
                    Msg::Invite {
                        action: p.action,
                        inviter: p.inviter_id,
                        name: text(&p.name),
                    }
                } else if let Some(p) = packet.downcast_ref::<PacketZcMentorshipResult>() {
                    Msg::Result(p.result, text(&p.name))
                } else if let Some(p) = packet.downcast_ref::<PacketZcMentorshipList>() {
                    Msg::List(
                        p.members
                            .iter()
                            .map(|m| (m.char_id, m.role, m.level, m.online, text(&m.name)))
                            .collect(),
                    )
                } else if let Some(p) = packet.downcast_ref::<PacketZcPosture>() {
                    Msg::Posture {
                        aid: p.aid,
                        posture: p.posture,
                    }
                } else {
                    continue;
                };
                out.push((to, message));
            }
        }
        out
    }

    fn messages(world: &World) -> Vec<(To, Msg)> {
        collect(&world.sent())
    }

    fn to(messages: &[(To, Msg)], char_id: u32) -> Vec<Msg> {
        messages
            .iter()
            .filter(|(target, _)| *target == To::Char(char_id))
            .map(|(_, message)| message.clone())
            .collect()
    }

    fn result(code: u8, name: &str) -> Msg {
        Msg::Result(code, name.to_string())
    }

    fn results(messages: &[(To, Msg)], char_id: u32) -> Vec<Msg> {
        to(messages, char_id)
            .into_iter()
            .filter(|message| matches!(message, Msg::Result(..)))
            .collect()
    }

    fn member(char_id: u32, role: u8, level: u16, online: u8, name: &str) -> Member {
        (char_id, role, level, online, name.to_string())
    }

    fn writes(world: &World) -> Vec<PersistenceEvent> {
        world
            .persisted()
            .into_iter()
            .filter(|event| {
                matches!(
                    event,
                    PersistenceEvent::SaveMentorship(_) | PersistenceEvent::DeleteMentorship(_) | PersistenceEvent::SaveMentorshipUsage(_)
                )
            })
            .collect()
    }

    fn fresh(char_id: u32, name: &str, level: u32, x: u16) -> Character {
        let mut character = idle_character();
        character.char_id = char_id;
        character.account_id += char_id - CHAR_ID;
        character.name = name.to_string();
        character.status.base_level = level;
        character.x = x;
        character.loaded_from_client_side = true;
        character
    }

    fn insert(world: &World, char_id: u32, name: &str, level: u32, x: u16) {
        world.server.state_mut().insert_character(fresh(char_id, name, level, x));
    }

    fn world() -> World {
        crate::tests::common::before_all();
        let world = World::with_character(fresh(MENTOR, "Walkiry", 60, 50));
        insert(&world, PUPIL, "Pupil", 20, 51);
        world.server.state_mut().mentorships.enabled = true;
        world
    }

    fn on<R>(world: &World, char_id: u32, action: impl FnOnce(&Server, &mut Character) -> R) -> R {
        let mut state = world.server.state_mut();
        let character = state.characters_mut().get_mut(&char_id).unwrap();
        action(&world.server, character)
    }

    fn mentorships<R>(world: &World, action: impl FnOnce(&mut Mentorships) -> R) -> R {
        action(&mut world.server.state_mut().mentorships)
    }

    fn logout(world: &World, char_id: u32) {
        world.server.state_mut().characters_mut().remove(&char_id);
    }

    fn name_of(char_id: u32) -> &'static str {
        match char_id {
            MENTOR => "Walkiry",
            PUPIL => "Pupil",
            THIRD => "Third",
            _ => "Ghost",
        }
    }

    fn relate(world: &World, mentor_id: u32, disciple_id: u32) {
        mentorships(world, |m| {
            m.relations.insert(
                disciple_id,
                Mentorship {
                    mentor_id,
                    mentor_name: name_of(mentor_id).to_string(),
                    disciple_name: name_of(disciple_id).to_string(),
                },
            );
        });
    }

    fn mentor_of(world: &World, disciple_id: u32) -> Option<u32> {
        mentorships(world, |m| m.relations.get(&disciple_id).map(|r| r.mentor_id))
    }

    fn game_event(world: &World, event: GameEvent, tick: u128) {
        world.server.add_to_next_tick(event);
        world.game_tick(tick);
    }

    fn request(world: &World, char_id: u32, action: MentorshipAction, target_id: u32, tick: u128) {
        let event = CharacterMentorshipRequest {
            char_id,
            action,
            target_id,
        };
        game_event(world, GameEvent::CharacterMentorshipRequest(event), tick);
    }

    fn reply(world: &World, char_id: u32, action: MentorshipAction, inviter_id: u32, accept: bool, tick: u128) {
        let event = CharacterMentorshipReply {
            char_id,
            action,
            inviter_id,
            accept,
        };
        game_event(world, GameEvent::CharacterMentorshipReply(event), tick);
    }

    fn posture_of(world: &World, char_id: u32) -> (Posture, bool) {
        on(world, char_id, |_, c| (c.move_mode.posture, c.is_sitting()))
    }

    const TRANSFERRING: (Posture, bool) = (Posture::Transferring, true);
    const STANDING: (Posture, bool) = (Posture::Standing, false);

    fn start_transfer(world: &World, tick: u128) {
        relate(world, MENTOR, PUPIL);
        request(world, MENTOR, TransferPower, PUPIL, tick);
        reply(world, PUPIL, TransferPower, MENTOR, true, tick);
        assert_eq!(posture_of(world, MENTOR), TRANSFERRING);
        assert_eq!(posture_of(world, PUPIL), TRANSFERRING);
        world.sent();
    }

    fn exp(world: &World, char_id: u32) -> (u32, u32) {
        on(world, char_id, |_, c| (c.status.base_exp, c.status.job_exp))
    }

    fn share(world: &World, char_id: u32, permyriad: u64) -> (u32, u32) {
        on(world, char_id, |server, c| {
            let of = |requirement: u32| (requirement as u64 * permyriad / 10_000).max(1) as u32;
            (
                of(server.character_service().next_base_level_required_exp(&c.status)),
                of(server.character_service().next_job_level_required_exp(&c.status)),
            )
        })
    }

    fn swordsman(world: &World, char_id: u32) {
        on(world, char_id, |_, c| {
            c.status.job = JobName::Swordsman.value() as u32;
            c.status.job_level = 30;
        });
    }

    fn usage(world: &World, char_id: u32) -> Option<DailyUsage> {
        mentorships(world, |m| m.usages.get(&char_id).copied())
    }

    fn set_usage(world: &World, char_id: u32, day: i32, ticks: u32) {
        mentorships(world, |m| m.usages.insert(char_id, DailyUsage { day, ticks }));
    }

    #[test]
    fn mentorship_handler_maps_actions() {
        crate::tests::common::before_all();
        let packetver = GlobalConfigService::instance().packetver();
        let request = |action: u8| {
            let mut packet = PacketCzMentorship::new(packetver);
            packet.set_action(action);
            packet.set_target_id(PUPIL);
            mentorship_event(MENTOR, &packet)
        };
        for (value, action) in [(0, List), (1, TakeDisciple), (2, AskMentor), (3, Leave), (4, TransferPower)] {
            assert_eq!(
                request(value),
                Some(GameEvent::CharacterMentorshipRequest(CharacterMentorshipRequest {
                    char_id: MENTOR,
                    action,
                    target_id: PUPIL
                }))
            );
        }
        assert_eq!((request(5), request(255)), (None, None));
        let answer = |action: u8, accept: u8| {
            let mut packet = PacketCzMentorshipReply::new(packetver);
            packet.set_action(action);
            packet.set_inviter_id(MENTOR);
            packet.set_accept(accept);
            mentorship_reply_event(PUPIL, &packet)
        };
        for (value, action) in [(1, TakeDisciple), (2, AskMentor), (4, TransferPower)] {
            for (byte, accept) in [(0, false), (1, true), (2, false)] {
                assert_eq!(
                    answer(value, byte),
                    Some(GameEvent::CharacterMentorshipReply(CharacterMentorshipReply {
                        char_id: PUPIL,
                        action,
                        inviter_id: MENTOR,
                        accept
                    }))
                );
            }
        }
        for value in [0, 3, 5, 255] {
            assert_eq!(answer(value, 1), None, "reply action {value}");
        }
    }

    #[test]
    fn mentorship_invite_accept_bonds() {
        let world = world();
        request(&world, MENTOR, TakeDisciple, PUPIL, T);
        let sent = messages(&world);
        assert_eq!(
            to(&sent, PUPIL),
            vec![Msg::Invite {
                action: 1,
                inviter: MENTOR,
                name: "Walkiry".to_string()
            }]
        );
        assert_eq!(to(&sent, MENTOR), vec![result(13, "Pupil")]);

        reply(&world, PUPIL, TakeDisciple, MENTOR, true, T + 10);
        assert_eq!(
            writes(&world),
            vec![PersistenceEvent::SaveMentorship(SaveMentorship {
                disciple_id: PUPIL,
                mentor_id: MENTOR
            })]
        );
        assert_eq!(
            mentorships(&world, |m| m.relations.get(&PUPIL).cloned()),
            Some(Mentorship {
                mentor_id: MENTOR,
                mentor_name: "Walkiry".to_string(),
                disciple_name: "Pupil".to_string()
            })
        );
        let sent = messages(&world);
        assert_eq!(
            to(&sent, MENTOR),
            vec![result(0, "Pupil"), Msg::List(vec![member(PUPIL, 1, 20, 1, "Pupil")])]
        );
        assert_eq!(
            to(&sent, PUPIL),
            vec![result(0, "Walkiry"), Msg::List(vec![member(MENTOR, 0, 60, 1, "Walkiry")])]
        );
    }

    #[test]
    fn mentorship_request_mentor_accept_bonds() {
        let world = world();
        request(&world, PUPIL, AskMentor, MENTOR, T);
        let sent = messages(&world);
        assert_eq!(
            to(&sent, MENTOR),
            vec![Msg::Invite {
                action: 2,
                inviter: PUPIL,
                name: "Pupil".to_string()
            }]
        );
        assert_eq!(to(&sent, PUPIL), vec![result(13, "Walkiry")]);
        reply(&world, MENTOR, AskMentor, PUPIL, true, T + 10);
        assert_eq!(mentor_of(&world, PUPIL), Some(MENTOR));
        assert_eq!(mentor_of(&world, MENTOR), None);
    }

    #[test]
    fn mentorship_refused_invite_changes_nothing() {
        let world = world();
        request(&world, MENTOR, TakeDisciple, PUPIL, T);
        world.sent();
        reply(&world, PUPIL, TakeDisciple, MENTOR, false, T + 10);
        assert_eq!(writes(&world), vec![]);
        assert_eq!(mentor_of(&world, PUPIL), None);
        assert_eq!(messages(&world), vec![(To::Char(MENTOR), result(2, "Pupil"))]);
    }

    #[test]
    fn mentorship_invite_expires_and_is_single_use() {
        let in_time = world();
        request(&in_time, MENTOR, TakeDisciple, PUPIL, T);
        reply(&in_time, PUPIL, TakeDisciple, MENTOR, true, T + 30_000);
        assert_eq!(mentor_of(&in_time, PUPIL), Some(MENTOR));

        let late = world();
        request(&late, MENTOR, TakeDisciple, PUPIL, T);
        late.sent();
        reply(&late, PUPIL, TakeDisciple, MENTOR, true, T + 30_001);
        assert_eq!(mentor_of(&late, PUPIL), None);
        assert_eq!(messages(&late), vec![(To::Char(PUPIL), result(12, "Walkiry"))]);
        reply(&late, PUPIL, TakeDisciple, MENTOR, true, T + 30_002);
        assert_eq!(messages(&late), vec![]);
    }

    #[test]
    fn mentorship_forged_reply_is_ignored() {
        let world = world();
        insert(&world, THIRD, "Third", 20, 52);
        reply(&world, PUPIL, TakeDisciple, MENTOR, true, T);
        assert_eq!(messages(&world), vec![]);
        request(&world, MENTOR, TakeDisciple, PUPIL, T);
        world.sent();
        reply(&world, PUPIL, TakeDisciple, THIRD, true, T + 1);
        reply(&world, PUPIL, TransferPower, MENTOR, true, T + 2);
        reply(&world, PUPIL, AskMentor, MENTOR, false, T + 3);
        reply(&world, THIRD, TakeDisciple, MENTOR, true, T + 4);
        assert_eq!(messages(&world), vec![]);
        assert_eq!(writes(&world), vec![]);
        assert_eq!(mentorships(&world, |m| m.relations.len()), 0);
        reply(&world, PUPIL, TakeDisciple, MENTOR, true, T + 5);
        assert_eq!(mentor_of(&world, PUPIL), Some(MENTOR));
    }

    #[test]
    fn mentorship_invite_requires_nearby_target() {
        let refused = |setup: &dyn Fn(&World), target: u32, name: &str| {
            let world = world();
            setup(&world);
            request(&world, MENTOR, TakeDisciple, target, T);
            assert_eq!(messages(&world), vec![(To::Char(MENTOR), result(3, name))]);
            assert!(mentorships(&world, |m| m.invites.is_empty()));
        };
        refused(&|_| {}, 999, "");
        refused(&|w| on(w, PUPIL, |_, c| c.loaded_from_client_side = false), PUPIL, "Pupil");
        refused(
            &|w| {
                on(w, PUPIL, |_, c| {
                    c.map_instance_key = MapInstanceKey::new("empty".to_string(), 1)
                })
            },
            PUPIL,
            "Pupil",
        );
        refused(&|w| on(w, PUPIL, |_, c| c.x = 60), PUPIL, "Pupil");
        refused(&|w| on(w, PUPIL, |_, c| c.y = 40), PUPIL, "Pupil");

        let edge = world();
        on(&edge, PUPIL, |_, c| (c.x, c.y) = (59, 59));
        request(&edge, MENTOR, TakeDisciple, PUPIL, T);
        assert_eq!(to(&messages(&edge), MENTOR), vec![result(13, "Pupil")]);

        let own = world();
        request(&own, MENTOR, TakeDisciple, MENTOR, T);
        assert_eq!(messages(&own), vec![]);
        assert!(mentorships(&own, |m| m.invites.is_empty()));
    }

    fn invite_answer(setup: impl FnOnce(&World)) -> Vec<Msg> {
        let world = world();
        setup(&world);
        request(&world, MENTOR, TakeDisciple, PUPIL, T);
        to(&messages(&world), MENTOR)
    }

    fn levels(mentor: u32, pupil: u32) -> impl FnOnce(&World) {
        move |world| {
            on(world, MENTOR, |_, c| c.status.base_level = mentor);
            on(world, PUPIL, |_, c| c.status.base_level = pupil);
        }
    }

    #[test]
    fn mentorship_level_rules() {
        assert_eq!(invite_answer(levels(49, 20)), vec![result(4, "Pupil")]);
        assert_eq!(invite_answer(levels(60, 51)), vec![result(4, "Pupil")]);
        assert_eq!(invite_answer(levels(50, 40)), vec![result(13, "Pupil")]);
        let world = world();
        levels(49, 20)(&world);
        request(&world, PUPIL, AskMentor, MENTOR, T);
        assert_eq!(messages(&world), vec![(To::Char(PUPIL), result(4, "Walkiry"))]);
    }

    #[test]
    fn mentorship_relation_limits() {
        assert_eq!(
            invite_answer(|w| [1001, 1002].into_iter().for_each(|id| relate(w, MENTOR, id))),
            vec![result(13, "Pupil")]
        );
        assert_eq!(
            invite_answer(|w| [1001, 1002, 1003].into_iter().for_each(|id| relate(w, MENTOR, id))),
            vec![result(5, "Pupil")]
        );
        assert_eq!(invite_answer(|w| relate(w, THIRD, PUPIL)), vec![result(6, "Pupil")]);
        assert_eq!(invite_answer(|w| relate(w, MENTOR, PUPIL)), vec![result(6, "Pupil")]);
        assert_eq!(invite_answer(|w| relate(w, PUPIL, MENTOR)), vec![result(6, "Pupil")]);
    }

    #[test]
    fn mentorship_invite_spam_is_limited() {
        let world = world();
        insert(&world, THIRD, "Third", 60, 52);
        request(&world, MENTOR, TakeDisciple, PUPIL, T);
        world.sent();
        request(&world, THIRD, TakeDisciple, PUPIL, T + 1);
        assert_eq!(messages(&world), vec![(To::Char(THIRD), result(8, "Pupil"))]);

        on(&world, THIRD, |_, c| c.status.base_level = 20);
        request(&world, MENTOR, TakeDisciple, THIRD, T + 2999);
        assert_eq!(messages(&world), vec![(To::Char(MENTOR), result(8, "Third"))]);
        request(&world, MENTOR, TakeDisciple, THIRD, T + 3000);
        assert_eq!(to(&messages(&world), MENTOR), vec![result(13, "Third")]);

        on(&world, THIRD, |_, c| c.status.base_level = 60);
        request(&world, THIRD, TakeDisciple, PUPIL, T + 30_001);
        assert_eq!(to(&messages(&world), THIRD), vec![result(13, "Pupil")]);
    }

    #[test]
    fn mentorship_accept_revalidates() {
        let accept_after = |change: &dyn Fn(&World)| {
            let world = world();
            request(&world, MENTOR, TakeDisciple, PUPIL, T);
            world.sent();
            change(&world);
            reply(&world, PUPIL, TakeDisciple, MENTOR, true, T + 10);
            assert_eq!(writes(&world), vec![]);
            assert_ne!(mentor_of(&world, PUPIL), Some(MENTOR));
            let sent = messages(&world);
            (results(&sent, MENTOR), results(&sent, PUPIL))
        };
        let both = |code| (vec![result(code, "Pupil")], vec![result(code, "Walkiry")]);
        assert_eq!(accept_after(&|w| relate(w, THIRD, PUPIL)), both(6));
        assert_eq!(
            accept_after(&|w| [1001, 1002, 1003].into_iter().for_each(|id| relate(w, MENTOR, id))),
            both(5)
        );
        assert_eq!(accept_after(&|w| on(w, PUPIL, |_, c| c.x = 70)), both(3));
        assert_eq!(accept_after(&|w| logout(w, MENTOR)), (vec![], vec![result(3, "")]));
    }

    #[test]
    fn mentorship_leave_and_expel() {
        for (actor, other) in [(PUPIL, MENTOR), (MENTOR, PUPIL)] {
            let world = world();
            relate(&world, MENTOR, PUPIL);
            request(&world, actor, Leave, other, T);
            assert_eq!(writes(&world), vec![PersistenceEvent::DeleteMentorship(PUPIL)]);
            assert_eq!(mentor_of(&world, PUPIL), None);
            let sent = messages(&world);
            assert_eq!(to(&sent, actor), vec![result(1, name_of(other)), Msg::List(vec![])]);
            assert_eq!(to(&sent, other), vec![result(1, name_of(actor)), Msg::List(vec![])]);
        }

        let offline = world();
        relate(&offline, MENTOR, PUPIL);
        logout(&offline, PUPIL);
        request(&offline, MENTOR, Leave, PUPIL, T);
        assert_eq!(writes(&offline), vec![PersistenceEvent::DeleteMentorship(PUPIL)]);
        assert_eq!(to(&messages(&offline), MENTOR), vec![result(1, "Pupil"), Msg::List(vec![])]);

        let stranger = world();
        insert(&stranger, THIRD, "Third", 20, 52);
        relate(&stranger, MENTOR, PUPIL);
        request(&stranger, THIRD, Leave, MENTOR, T);
        request(&stranger, MENTOR, Leave, 999, T + 1);
        assert_eq!(writes(&stranger), vec![]);
        assert_eq!(mentor_of(&stranger, PUPIL), Some(MENTOR));
        let sent = messages(&stranger);
        assert_eq!(to(&sent, THIRD), vec![result(7, "Walkiry")]);
        assert_eq!(to(&sent, MENTOR), vec![result(7, "")]);
    }

    #[test]
    fn mentorship_list_content() {
        let world = world();
        request(&world, MENTOR, List, 0, T);
        assert_eq!(messages(&world), vec![(To::Char(MENTOR), Msg::List(vec![]))]);

        relate(&world, MENTOR, PUPIL);
        relate(&world, MENTOR, 777);
        relate(&world, 888, MENTOR);
        request(&world, MENTOR, List, 12345, T + 1);
        let expected = Msg::List(vec![
            member(888, 0, 0, 0, "Ghost"),
            member(777, 1, 0, 0, "Ghost"),
            member(PUPIL, 1, 20, 1, "Pupil"),
        ]);
        assert_eq!(messages(&world), vec![(To::Char(MENTOR), expected.clone())]);

        game_event(&world, GameEvent::CharacterLoadedFromClientSide(MENTOR), T + 2);
        assert_eq!(to(&messages(&world), MENTOR), vec![expected]);
        insert(&world, THIRD, "Third", 20, 52);
        game_event(&world, GameEvent::CharacterLoadedFromClientSide(THIRD), T + 3);
        assert_eq!(to(&messages(&world), THIRD), vec![]);
    }

    #[test]
    fn mentorship_disabled_feature_replies_closed() {
        let world = world();
        relate(&world, MENTOR, PUPIL);
        mentorships(&world, |m| m.enabled = false);
        for (index, action) in [List, TakeDisciple, AskMentor, Leave, TransferPower].into_iter().enumerate() {
            request(&world, MENTOR, action, PUPIL, T + index as u128);
            assert_eq!(messages(&world), vec![(To::Char(MENTOR), result(14, ""))], "{action:?}");
        }
        reply(&world, PUPIL, TakeDisciple, MENTOR, true, T + 10);
        assert_eq!(messages(&world), vec![(To::Char(PUPIL), result(14, ""))]);
        assert_eq!(writes(&world), vec![]);
        assert_eq!(mentor_of(&world, PUPIL), Some(MENTOR));
    }

    #[test]
    fn mentorship_transfer_starts_for_both() {
        let world = world();
        relate(&world, MENTOR, PUPIL);
        request(&world, MENTOR, TransferPower, PUPIL, T);
        let sent = messages(&world);
        assert_eq!(
            to(&sent, PUPIL),
            vec![Msg::Invite {
                action: 4,
                inviter: MENTOR,
                name: "Walkiry".to_string()
            }]
        );
        assert_eq!(to(&sent, MENTOR), vec![result(13, "Pupil")]);
        assert_eq!(posture_of(&world, MENTOR), STANDING);

        reply(&world, PUPIL, TransferPower, MENTOR, true, T + 10);
        assert_eq!(posture_of(&world, MENTOR), TRANSFERRING);
        assert_eq!(posture_of(&world, PUPIL), TRANSFERRING);
        let sent = messages(&world);
        for expected in [
            (To::Area(50, 50), Msg::Posture { aid: MENTOR, posture: 2 }),
            (To::Area(51, 50), Msg::Posture { aid: PUPIL, posture: 2 }),
        ] {
            assert!(sent.contains(&expected), "{expected:?} missing in {sent:?}");
        }
        assert_eq!(results(&sent, MENTOR), vec![result(10, "Pupil")]);
        assert_eq!(results(&sent, PUPIL), vec![result(10, "Walkiry")]);
        assert_eq!((exp(&world, MENTOR), exp(&world, PUPIL)), ((0, 0), (0, 0)));
        assert_eq!(
            mentorships(&world, |m| m.transfers.clone()),
            vec![Transfer {
                mentor_id: MENTOR,
                disciple_id: PUPIL,
                next_exp_at: T + 10 + INTERVAL
            }]
        );
    }

    #[test]
    fn mentorship_transfer_rules() {
        let refused = |setup: &dyn Fn(&World), from: u32, target: u32, code: u8| {
            let world = world();
            insert(&world, THIRD, "Third", 20, 52);
            relate(&world, MENTOR, PUPIL);
            setup(&world);
            request(&world, from, TransferPower, target, T);
            assert_eq!(messages(&world), vec![(To::Char(from), result(code, name_of(target)))]);
            assert_eq!(posture_of(&world, from), STANDING);
        };
        refused(&|_| {}, PUPIL, MENTOR, 7);
        refused(&|_| {}, MENTOR, THIRD, 7);
        refused(&|w| on(w, PUPIL, |_, c| c.status.base_level = 51), MENTOR, PUPIL, 4);
        refused(&|w| on(w, PUPIL, |_, c| c.x = 54), MENTOR, PUPIL, 3);
        refused(&|w| set_usage(w, MENTOR, 0, 5), MENTOR, PUPIL, 9);
        refused(&|w| set_usage(w, PUPIL, 0, 3), MENTOR, PUPIL, 9);

        let edge = world();
        relate(&edge, MENTOR, PUPIL);
        on(&edge, PUPIL, |_, c| c.x = 53);
        set_usage(&edge, MENTOR, 0, 4);
        set_usage(&edge, PUPIL, 0, 2);
        request(&edge, MENTOR, TransferPower, PUPIL, T);
        assert_eq!(to(&messages(&edge), MENTOR), vec![result(13, "Pupil")]);
    }

    fn walk(world: &World, char_id: u32, tick: u128) {
        let (x, y) = on(world, char_id, |_, c| (c.x, c.y));
        world.server.add_to_next_movement_tick(GameEvent::CharacterMove(CharacterMovement {
            char_id,
            start_at: tick,
            destination: Position { x, y: y + 3, dir: 0 },
            current_position: Position { x, y, dir: 0 },
            path: vec![Movement::new(x, y + 3, 0), Movement::new(x, y + 2, 0), Movement::new(x, y + 1, 0)],
            cancel_attack: false,
        }));
        world.movement_tick(tick);
    }

    fn stun(world: &World, char_id: u32, tick: u128) {
        game_event(
            world,
            GameEvent::CharacterApplyStatusEffect(CharacterApplyStatusEffect {
                char_id,
                application: application(StatusEffect::Stun, 60_000),
            }),
            tick,
        );
    }

    #[test]
    fn mentorship_transfer_start_is_all_or_nothing() {
        let occupy = |world: &World, party: u32| {
            insert(world, THIRD, "Third", 20, 52);
            relate(world, party, THIRD);
            for id in [party, THIRD] {
                on(world, id, |_, c| {
                    c.transition_to_sitting();
                    c.move_mode.posture = Posture::Transferring;
                });
            }
            mentorships(world, |m| {
                m.transfers.push(Transfer {
                    mentor_id: party,
                    disciple_id: THIRD,
                    next_exp_at: u128::MAX,
                })
            });
        };
        let spoilers: [(&str, &dyn Fn(&World, u32)); 5] = [
            ("dead", &|w, id| on(w, id, |_, c| c.status.hp = 0)),
            ("mounted", &|w, id| on(w, id, |_, c| c.move_mode.mounted = true)),
            ("moving", &|w, id| walk(w, id, T)),
            ("stunned", &|w, id| {
                on(w, id, |server, c| {
                    server
                        .server_service()
                        .character_apply_status_effect(server.state(), c, application(StatusEffect::Stun, 60_000), T);
                })
            }),
            ("transferring", &occupy),
        ];
        for (label, spoil) in spoilers {
            for party in [MENTOR, PUPIL] {
                let before = |world: &World| (posture_of(world, MENTOR), posture_of(world, PUPIL));
                let at_invite = world();
                relate(&at_invite, MENTOR, PUPIL);
                spoil(&at_invite, party);
                let postures = before(&at_invite);
                at_invite.sent();
                request(&at_invite, MENTOR, TransferPower, PUPIL, T + 1);
                let sent = messages(&at_invite);
                assert_eq!(to(&sent, MENTOR), vec![result(8, "Pupil")], "{label} {party}");
                assert_eq!(to(&sent, PUPIL), vec![], "{label} {party}");
                assert_eq!(before(&at_invite), postures, "{label} {party}");

                let at_accept = world();
                relate(&at_accept, MENTOR, PUPIL);
                request(&at_accept, MENTOR, TransferPower, PUPIL, T);
                spoil(&at_accept, party);
                let postures = before(&at_accept);
                at_accept.sent();
                reply(&at_accept, PUPIL, TransferPower, MENTOR, true, T + 1);
                let sent = messages(&at_accept);
                assert_eq!(results(&sent, MENTOR), vec![result(8, "Pupil")], "{label} {party}");
                assert_eq!(results(&sent, PUPIL), vec![result(8, "Walkiry")], "{label} {party}");
                assert_eq!(before(&at_accept), postures, "{label} {party}");
                assert!(
                    !sent.iter().any(|(_, m)| matches!(m, Msg::Posture { posture: 2, .. })),
                    "{label} {party}: {sent:?}"
                );
            }
        }
    }

    #[test]
    fn mentorship_posture_cannot_be_requested() {
        crate::tests::common::before_all();
        let mut packet = PacketCzPosture::new(GlobalConfigService::instance().packetver());
        packet.set_posture(2);
        assert_eq!(posture_event(CHAR_ID, &packet), None);
    }

    #[test]
    fn mentorship_transfer_from_meditation() {
        let world = world();
        for id in [MENTOR, PUPIL] {
            on(&world, id, |server, c| {
                server.character_service().set_posture(c, Posture::Meditating)
            });
            assert_eq!(posture_of(&world, id), (Posture::Meditating, true));
        }
        start_transfer(&world, T);
    }

    #[test]
    fn mentorship_transfer_grants_exp_per_interval() {
        let world = world();
        swordsman(&world, MENTOR);
        swordsman(&world, PUPIL);
        start_transfer(&world, T);
        let (mentor, pupil) = (share(&world, MENTOR, 5), share(&world, PUPIL, 20));
        assert!(mentor.0 > 1 && mentor.1 > 1 && pupil.0 > 1 && pupil.1 > 1);
        world.game_tick(T + INTERVAL - 1);
        assert_eq!((exp(&world, MENTOR), exp(&world, PUPIL)), ((0, 0), (0, 0)));
        world.game_tick(T + INTERVAL);
        assert_eq!((exp(&world, MENTOR), exp(&world, PUPIL)), (mentor, pupil));
        world.sent();

        let mut config = GlobalConfigService::instance().config().clone();
        config.game.base_exp_rate = 5.0;
        config.game.job_exp_rate = 5.0;
        let boosted = GlobalConfigService::instance().leaked_copy_with(config);
        let (notification_sender, _notifications) = sync_channel::<Notification>(4096);
        let (persistence_sender, _persistence) = sync_channel::<PersistenceEvent>(256);
        let service = CharacterService::new(
            notification_sender.clone(),
            persistence_sender,
            Arc::new(MockedRepository),
            boosted,
            SkillTreeService::new(notification_sender, boosted),
            StatusService::instance(),
            Arc::new(TasksQueue::new()),
        );
        service.update_transfers(world.server.state_mut().as_mut(), T + 2 * INTERVAL);
        assert_eq!(exp(&world, MENTOR), (2 * mentor.0, 2 * mentor.1));
        assert_eq!(exp(&world, PUPIL), (2 * pupil.0, 2 * pupil.1));
    }

    #[test]
    fn mentorship_transfer_does_not_catch_up() {
        let world = world();
        swordsman(&world, PUPIL);
        start_transfer(&world, T);
        let pupil = share(&world, PUPIL, 20);
        world.game_tick(T + 5 * INTERVAL);
        assert_eq!(exp(&world, PUPIL), pupil);
        assert_eq!(usage(&world, PUPIL), Some(DailyUsage { day: 0, ticks: 1 }));
        world.game_tick(T + 6 * INTERVAL - 1);
        assert_eq!(exp(&world, PUPIL), pupil);
        world.game_tick(T + 6 * INTERVAL);
        assert_eq!(exp(&world, PUPIL), (2 * pupil.0, 2 * pupil.1));
    }

    #[test]
    fn mentorship_transfer_exp_bounds() {
        let world = world();
        on(&world, MENTOR, |_, c| {
            c.status.base_level = 99;
            c.status.job_level = 10;
            c.status.base_exp = 5;
            c.status.job_exp = 7;
        });
        on(&world, PUPIL, |_, c| c.status.base_level = 1);
        start_transfer(&world, T);
        world.game_tick(T + INTERVAL);
        assert_eq!(exp(&world, MENTOR), (5, 7));
        assert_eq!(exp(&world, PUPIL), (1, 1));
        assert_eq!(posture_of(&world, MENTOR), TRANSFERRING);

        let job_capped = self::world();
        on(&job_capped, MENTOR, |_, c| c.status.job_level = 10);
        start_transfer(&job_capped, T);
        job_capped.game_tick(T + INTERVAL);
        assert_eq!(exp(&job_capped, MENTOR), (share(&job_capped, MENTOR, 5).0, 0));
    }

    #[test]
    fn mentorship_transfer_levels_up() {
        let world = world();
        swordsman(&world, PUPIL);
        let gain = share(&world, PUPIL, 20);
        on(&world, PUPIL, |server, c| {
            c.status.base_exp = server.character_service().next_base_level_required_exp(&c.status) - 1;
            c.status.job_exp = server.character_service().next_job_level_required_exp(&c.status) - 1;
        });
        start_transfer(&world, T);
        world.game_tick(T + INTERVAL);
        on(&world, PUPIL, |_, c| {
            assert_eq!((c.status.base_level, c.status.job_level), (21, 31))
        });
        let after = (gain.0 - 1, gain.1 - 1);
        assert_eq!(exp(&world, PUPIL), after);
        assert_eq!(posture_of(&world, PUPIL), TRANSFERRING);
        let next = share(&world, PUPIL, 20);
        world.game_tick(T + 2 * INTERVAL);
        assert_eq!(exp(&world, PUPIL), (after.0 + next.0, after.1 + next.1));
    }

    fn usage_write(char_id: u32, used_ticks: u32) -> PersistenceEvent {
        PersistenceEvent::SaveMentorshipUsage(SaveMentorshipUsage {
            char_id,
            day: 0,
            used_ticks,
        })
    }

    #[test]
    fn mentorship_transfer_stops_at_daily_limit() {
        let world = world();
        swordsman(&world, PUPIL);
        start_transfer(&world, T);
        let pupil = share(&world, PUPIL, 20);
        for count in 1..=2 {
            world.game_tick(T + count as u128 * INTERVAL);
            assert_eq!(writes(&world), vec![usage_write(MENTOR, count), usage_write(PUPIL, count)]);
            assert_eq!(posture_of(&world, PUPIL), TRANSFERRING);
            world.sent();
        }
        world.game_tick(T + 3 * INTERVAL);
        assert_eq!(writes(&world), vec![usage_write(MENTOR, 3), usage_write(PUPIL, 3)]);
        let sent = messages(&world);
        assert_eq!(results(&sent, MENTOR), vec![result(9, "Pupil")]);
        assert_eq!(results(&sent, PUPIL), vec![result(9, "Walkiry")]);
        assert_eq!((posture_of(&world, MENTOR), posture_of(&world, PUPIL)), (STANDING, STANDING));
        assert!(mentorships(&world, |m| m.transfers.is_empty()));
        world.game_tick(T + 4 * INTERVAL);
        assert_eq!(writes(&world), vec![]);
        assert_eq!(exp(&world, PUPIL), (3 * pupil.0, 3 * pupil.1));

        let mentor_limit = self::world();
        set_usage(&mentor_limit, MENTOR, 0, 4);
        start_transfer(&mentor_limit, T);
        mentor_limit.game_tick(T + INTERVAL);
        assert_eq!(writes(&mentor_limit), vec![usage_write(MENTOR, 5), usage_write(PUPIL, 1)]);
        assert_eq!(results(&messages(&mentor_limit), PUPIL), vec![result(9, "Walkiry")]);
        assert_eq!(posture_of(&mentor_limit, PUPIL), STANDING);
    }

    #[test]
    fn mentorship_daily_limit_resets_at_midnight_only() {
        let world = world();
        set_usage(&world, PUPIL, 0, 3);
        relate(&world, MENTOR, PUPIL);
        request(&world, PUPIL, Leave, MENTOR, T);
        request(&world, MENTOR, TakeDisciple, PUPIL, T + 1);
        reply(&world, PUPIL, TakeDisciple, MENTOR, true, T + 2);
        assert_eq!(mentor_of(&world, PUPIL), Some(MENTOR));
        world.sent();
        let ask = |tick| {
            request(&world, MENTOR, TransferPower, PUPIL, tick);
            results(&messages(&world), MENTOR)
        };
        assert_eq!(ask(T + 5000), vec![result(9, "Pupil")]);
        assert_eq!(ask(MIDNIGHT_UTC7 - 1), vec![result(9, "Pupil")]);
        assert_eq!(ask(MIDNIGHT_UTC7), vec![result(13, "Pupil")]);
        reply(&world, PUPIL, TransferPower, MENTOR, true, MIDNIGHT_UTC7);
        world.game_tick(MIDNIGHT_UTC7 + INTERVAL);
        assert_eq!(usage(&world, PUPIL), Some(DailyUsage { day: 1, ticks: 1 }));
        assert_eq!(posture_of(&world, PUPIL), TRANSFERRING);
    }

    fn assert_transfer_stopped(world: &World, label: &str, started_at: u128) {
        let sent = messages(world);
        assert_eq!(results(&sent, MENTOR), vec![result(11, "Pupil")], "{label}");
        assert_eq!(results(&sent, PUPIL), vec![result(11, "Walkiry")], "{label}");
        assert!(mentorships(world, |m| m.transfers.is_empty()), "{label}");
        let gained = (exp(world, MENTOR), exp(world, PUPIL));
        assert!((gained.0).0 > 0 && (gained.1).0 > 0, "{label}: {gained:?}");
        world.game_tick(started_at + 3 * INTERVAL);
        assert_eq!((exp(world, MENTOR), exp(world, PUPIL)), gained, "{label}");
    }

    #[test]
    fn mentorship_transfer_interrupted_by_either() {
        let at = T + INTERVAL + 10;
        let hit = |target_id, damage| {
            GameEvent::CharacterDamage(Damage {
                target_id,
                attacker_id: MOB_ID,
                damage,
                attacked_at: T,
                damage_motion: 0,
                element: Element::Neutral,
            })
        };
        let causes: [(&str, &dyn Fn(&World, u32)); 8] = [
            ("walk", &|w, id| {
                walk(w, id, at);
                w.game_tick(at);
            }),
            ("attack", &|w, id| {
                w.publish_mob(52, 50);
                let attack = CharacterAttack {
                    char_id: id,
                    target_id: MOB_ID,
                    repeat: true,
                };
                game_event(w, GameEvent::CharacterAttack(attack), at);
            }),
            ("skill", &|w, id| {
                w.publish_mob(52, 50);
                let skill = CharacterUseSkill {
                    char_id: id,
                    target_id: MOB_ID,
                    skill_id: SkillEnum::MgFirebolt.id(),
                    skill_level: 1,
                };
                game_event(w, GameEvent::CharacterUseSkill(skill), at);
            }),
            ("hit", &|w, id| game_event(w, hit(id, 1), at)),
            ("stun", &|w, id| stun(w, id, at)),
            ("die", &|w, id| {
                assert!(on(w, id, |server, c| server.character_service().take_dot_damage(c, 100_000)));
                w.game_tick(at);
            }),
            ("mount", &|w, id| {
                game_event(
                    w,
                    GameEvent::CharacterSetMount(CharacterSetMount { char_id: id, mount: true }),
                    at,
                )
            }),
            ("stand", &|w, id| {
                let stand = CharacterSetPosture {
                    char_id: id,
                    posture: Posture::Standing,
                };
                game_event(w, GameEvent::CharacterSetPosture(stand), at);
            }),
        ];
        for (label, cause) in causes {
            for party in [MENTOR, PUPIL] {
                let world = world();
                start_transfer(&world, T);
                world.game_tick(T + INTERVAL);
                world.sent();
                cause(&world, party);
                for id in [MENTOR, PUPIL] {
                    assert_eq!(on(&world, id, |_, c| c.move_mode.posture), Posture::Standing, "{label} {party}");
                }
                assert_transfer_stopped(&world, label, T);
            }
        }

        let dot = world();
        start_transfer(&dot, T);
        assert!(!on(&dot, PUPIL, |server, c| server.character_service().take_dot_damage(c, 1)));
        dot.game_tick(T + 10);
        assert_eq!(posture_of(&dot, PUPIL), TRANSFERRING);
        assert_eq!(posture_of(&dot, MENTOR), TRANSFERRING);
    }

    #[test]
    fn mentorship_transfer_ends_on_map_change_or_logout() {
        for (party, other) in [(MENTOR, PUPIL), (PUPIL, MENTOR)] {
            let moved = world();
            start_transfer(&moved, T);
            on(&moved, party, |server, c| {
                let key = MapInstanceKey::new("prontera".to_string(), 0);
                server.character_service().change_map(&key, Position { x: 60, y: 61, dir: 0 }, c);
            });
            moved.game_tick(T + 10);
            assert_eq!(posture_of(&moved, other), STANDING);
            assert_eq!(results(&messages(&moved), other), vec![result(11, name_of(party))]);
            assert!(mentorships(&moved, |m| m.transfers.is_empty()));

            let gone = world();
            start_transfer(&gone, T);
            logout(&gone, party);
            gone.game_tick(T + INTERVAL);
            assert_eq!(posture_of(&gone, other), STANDING);
            assert_eq!(
                messages(&gone).iter().filter(|(_, m)| *m == result(11, name_of(party))).count(),
                1
            );
            assert!(mentorships(&gone, |m| m.transfers.is_empty()));
            assert_eq!(exp(&gone, other), (0, 0));
        }
    }

    #[test]
    fn mentorship_transfer_not_resumed_after_relog() {
        let world = world();
        start_transfer(&world, T);
        logout(&world, PUPIL);
        insert(&world, PUPIL, "Pupil", 20, 51);
        world.game_tick(T + INTERVAL);
        assert_eq!((posture_of(&world, MENTOR), posture_of(&world, PUPIL)), (STANDING, STANDING));
        assert!(mentorships(&world, |m| m.transfers.is_empty()));
        world.game_tick(T + 2 * INTERVAL);
        assert_eq!((exp(&world, MENTOR), exp(&world, PUPIL)), ((0, 0), (0, 0)));
        assert_eq!(mentor_of(&world, PUPIL), Some(MENTOR));
    }

    #[test]
    fn mentorship_transfer_ends_with_relation_or_posture() {
        let expelled = world();
        start_transfer(&expelled, T);
        request(&expelled, MENTOR, Leave, PUPIL, T + 10);
        assert_eq!(
            (posture_of(&expelled, MENTOR), posture_of(&expelled, PUPIL)),
            (STANDING, STANDING)
        );
        assert_eq!(
            results(&messages(&expelled), PUPIL),
            vec![result(1, "Walkiry"), result(11, "Walkiry")]
        );
        assert!(mentorships(&expelled, |m| m.transfers.is_empty()));

        let meditates = world();
        start_transfer(&meditates, T);
        let meditate = CharacterSetPosture {
            char_id: PUPIL,
            posture: Posture::Meditating,
        };
        game_event(&meditates, GameEvent::CharacterSetPosture(meditate), T + 10);
        assert_eq!(posture_of(&meditates, PUPIL), (Posture::Meditating, true));
        assert_eq!(posture_of(&meditates, MENTOR), STANDING);
        assert_eq!(results(&messages(&meditates), MENTOR), vec![result(11, "Pupil")]);
        assert!(mentorships(&meditates, |m| m.transfers.is_empty()));
    }

    #[test]
    fn mentorship_transfer_seen_by_newcomers() {
        let world = world();
        start_transfer(&world, T);
        for id in [MENTOR, PUPIL] {
            let item = on(&world, id, |_, c| c.to_map_item());
            world.map_instance.state_mut().insert_item(item);
        }
        world.map_instance.publish_view();
        insert(&world, THIRD, "Third", 20, 52);
        let view = world.map_instance.view();
        on(&world, THIRD, |server, c| {
            server.character_service().load_units_in_fov(
                server.state(),
                c,
                view.as_ref(),
                &FovGrid::of_instance(server.state(), &world.map_instance, view.as_ref()),
                T,
            )
        });
        let seen = to(&messages(&world), THIRD);
        for aid in [MENTOR, PUPIL] {
            assert!(seen.contains(&Msg::Posture { aid, posture: 2 }), "{seen:?}");
        }

        for id in [MENTOR, PUPIL] {
            on(&world, id, |_, c| {
                c.move_mode.stamina = 50;
                c.move_mode.last_stamina_regen_at = T;
            });
        }
        world.game_tick(T + 1000);
        for id in [MENTOR, PUPIL] {
            assert_eq!(on(&world, id, |_, c| c.move_mode.stamina), 55);
        }
    }
}

#[cfg(feature = "integration_tests")]
mod integration {
    use std::fs;

    use sqlx::Executor;

    use crate::repository::MentorshipRepository;
    use crate::repository::model::char_model::CharInsertModel;
    use crate::server::model::mentorship::{DailyUsage, Mentorship};
    use crate::tests::common::integration_test::{before_all, pg_repository, server};

    /// Pool connections stay bound to the runtime that opened them.
    async fn on_server_runtime<F: std::future::Future<Output = ()> + Send + 'static>(future: F) {
        if let Err(e) = server().runtime().spawn(future).await {
            std::panic::resume_unwind(e.into_panic());
        }
    }

    /// The database container is reused between runs: ids must be fresh.
    fn run_id() -> u32 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_nanos()
            % 1_000_000
    }

    async fn seed_char(account_id: i32, name: &str) -> u32 {
        let repository = server().repository.clone();
        let character = CharInsertModel {
            account_id,
            char_num: 0,
            name: name.to_string(),
            class: 0,
            zeny: 0,
            status_point: 0,
            str: 1,
            agi: 1,
            vit: 1,
            int: 1,
            dex: 1,
            luk: 1,
            max_hp: 40,
            hp: 40,
            max_sp: 11,
            sp: 11,
            hair: 1,
            hair_color: 1,
            last_map: "prontera".to_string(),
            last_x: 150,
            last_y: 150,
            save_map: "prontera".to_string(),
            save_x: 150,
            save_y: 150,
            sex: "M".to_string(),
            inventory_slots: 100,
        };
        repository.character_insert(&character).await.unwrap();
        repository.character_info(account_id, name).await.unwrap().data.gid
    }

    async fn relation_of(disciple_id: u32) -> Option<Mentorship> {
        let relations = pg_repository().load_mentorships().await.unwrap();
        relations
            .into_iter()
            .find(|(id, _)| *id == disciple_id)
            .map(|(_, relation)| relation)
    }

    #[tokio::test]
    async fn mentorship_repository_roundtrip() {
        before_all().await;
        on_server_runtime(async move {
            let run = run_id();
            let account = 5_000_000 + run as i32 * 10;
            let names = [format!("MtMaster{run}"), format!("MtPupil{run}"), format!("MtOther{run}")];
            let mentor = seed_char(account, &names[0]).await;
            let disciple = seed_char(account + 1, &names[1]).await;
            let other = seed_char(account + 2, &names[2]).await;
            let relation = |mentor_id: u32, mentor_name: &str| Mentorship {
                mentor_id,
                mentor_name: mentor_name.to_string(),
                disciple_name: names[1].clone(),
            };
            let repository = pg_repository();

            repository.save_mentorship(disciple, mentor).await.unwrap();
            assert_eq!(relation_of(disciple).await, Some(relation(mentor, &names[0])));
            repository.save_mentorship(disciple, other).await.unwrap();
            assert_eq!(relation_of(disciple).await, Some(relation(other, &names[2])));
            repository.delete_mentorship(disciple).await.unwrap();
            assert_eq!(relation_of(disciple).await, None);
            repository.save_mentorship(disciple, 2_000_000_000).await.unwrap();
            assert_eq!(relation_of(disciple).await, None);
            repository.delete_mentorship(disciple).await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn mentorship_usage_roundtrip() {
        before_all().await;
        on_server_runtime(async move {
            let char_id = 1_500_000_000 + run_id();
            let repository = pg_repository();
            repository.save_mentorship_usage(char_id, 20000, 2).await.unwrap();
            repository.save_mentorship_usage(char_id, 20001, 7).await.unwrap();
            let usages = repository.load_mentorship_usages().await.unwrap();
            let own: Vec<DailyUsage> = usages
                .into_iter()
                .filter(|(id, _)| *id == char_id)
                .map(|(_, usage)| usage)
                .collect();
            assert_eq!(own, vec![DailyUsage { day: 20001, ticks: 7 }]);

            let script = fs::read_to_string("../db/add_mentorship_tables.sql").unwrap();
            repository.pool.execute(script.as_str()).await.unwrap();
            repository.pool.execute(script.as_str()).await.unwrap();
        })
        .await;
    }
}
