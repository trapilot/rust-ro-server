use std::collections::HashMap;

use configuration::configuration::MentorshipConfig;
use packets::packets::{MentorshipMember, Packet, PacketZcMentorshipInvite, PacketZcMentorshipList, PacketZcMentorshipResult};

use crate::server::model::events::client_notification::{CharNotification, Notification};
use crate::server::model::events::game_event::{CharacterMentorshipReply, CharacterMentorshipRequest};
use crate::server::model::events::persistence_event::{PersistenceEvent, SaveMentorship, SaveMentorshipUsage};
use crate::server::model::mentorship::{
    Invite, Mentorship, MentorshipAction, MentorshipResult, Mentorships, Transfer, day_of, levels_match,
};
use crate::server::model::move_mode::Posture;
use crate::server::service::character::character_service::CharacterService;
use crate::server::state::character::Character;
use crate::server::state::server::ServerState;
use crate::util::hasher::NoopHasherU32;
use crate::util::string::StringUtil;

type Characters = HashMap<u32, Character, NoopHasherU32>;

const ROLE_MENTOR: u8 = 0;
const ROLE_DISCIPLE: u8 = 1;

impl CharacterService {
    pub fn mentorship_request(&self, state: &mut ServerState, event: CharacterMentorshipRequest, tick: u128) {
        let (characters, mentorships) = state.characters_and_mentorships_mut();
        if !characters.contains_key(&event.char_id) {
            return;
        }
        if !mentorships.enabled {
            return self.send_mentorship_result(event.char_id, MentorshipResult::Closed, "");
        }
        match event.action {
            MentorshipAction::List => self.send_mentorship_list(characters, mentorships, event.char_id),
            MentorshipAction::Leave => self.end_mentorship(characters, mentorships, event.char_id, event.target_id),
            MentorshipAction::TakeDisciple | MentorshipAction::AskMentor | MentorshipAction::Transfer => {
                self.invite_to_mentorship(characters, mentorships, event, tick)
            }
        }
    }

    pub fn mentorship_reply(&self, state: &mut ServerState, event: CharacterMentorshipReply, tick: u128) {
        let (characters, mentorships) = state.characters_and_mentorships_mut();
        if !characters.contains_key(&event.char_id) {
            return;
        }
        if !mentorships.enabled {
            return self.send_mentorship_result(event.char_id, MentorshipResult::Closed, "");
        }
        let Some(invite) = mentorships
            .invites
            .get(&event.char_id)
            .copied()
            .filter(|invite| invite.inviter_id == event.inviter_id && invite.action == event.action)
        else {
            return;
        };
        mentorships.invites.remove(&event.char_id);
        let (inviter, replier) = (invite.inviter_id, event.char_id);
        if tick > invite.expires_at {
            return self.send_mentorship_result(replier, MentorshipResult::InviteExpired, &name_of(characters, inviter));
        }
        if !event.accept {
            return self.send_mentorship_result(inviter, MentorshipResult::Refused, &name_of(characters, replier));
        }
        let cfg = self.mentorship_config();
        let error = if within(characters, inviter, replier, cfg.invite_range_cells) {
            self.mentorship_error(characters, mentorships, invite.action, inviter, replier, tick)
        } else {
            Some(MentorshipResult::NotNearby)
        };
        if let Some(error) = error {
            return self.send_to_pair(characters, inviter, replier, error);
        }
        let (mentor_id, disciple_id) = roles(invite.action, inviter, replier);
        if invite.action == MentorshipAction::Transfer {
            self.start_transfer(characters, mentorships, mentor_id, disciple_id, tick);
        } else {
            self.bond(characters, mentorships, mentor_id, disciple_id);
        }
    }

    pub fn send_mentorship_list_if_related(&self, state: &mut ServerState, char_id: u32) {
        let (characters, mentorships) = state.characters_and_mentorships_mut();
        if mentorships.enabled && mentorships.has_relation(char_id) {
            self.send_mentorship_list(characters, mentorships, char_id);
        }
    }

    pub fn update_transfers(&self, state: &mut ServerState, tick: u128) {
        let (characters, mentorships) = state.characters_and_mentorships_mut();
        if mentorships.transfers.is_empty() {
            return;
        }
        for mut transfer in std::mem::take(&mut mentorships.transfers) {
            let stop = if !self.transfer_is_valid(characters, mentorships, &transfer) {
                Some(MentorshipResult::TransferEnded)
            } else if tick >= transfer.next_exp_at {
                transfer.next_exp_at = tick + self.mentorship_config().transfer_interval_ms as u128;
                let exhausted = self.grant_transfer_tick(characters, mentorships, &transfer, tick);
                exhausted.then_some(MentorshipResult::DailyLimitReached)
            } else {
                None
            };
            match stop {
                Some(result) => self.stop_transfer(characters, mentorships, &transfer, result),
                None => mentorships.transfers.push(transfer),
            }
        }
    }

    fn transfer_is_valid(&self, characters: &Characters, mentorships: &Mentorships, transfer: &Transfer) -> bool {
        let seated = |char_id: u32| {
            characters
                .get(&char_id)
                .is_some_and(|character| character.move_mode.posture == Posture::Transferring)
        };
        seated(transfer.mentor_id)
            && seated(transfer.disciple_id)
            && within(
                characters,
                transfer.mentor_id,
                transfer.disciple_id,
                self.mentorship_config().transfer_range_cells,
            )
            && mentorships.is_mentor_of(transfer.mentor_id, transfer.disciple_id)
    }

    fn grant_transfer_tick(&self, characters: &mut Characters, mentorships: &mut Mentorships, transfer: &Transfer, tick: u128) -> bool {
        let cfg = self.mentorship_config();
        let day = day_of(tick, cfg.day_utc_offset_minutes);
        let mut exhausted = false;
        for (char_id, permyriad, daily_ticks) in [
            (transfer.mentor_id, cfg.mentor_exp_permyriad, cfg.mentor_daily_ticks),
            (transfer.disciple_id, cfg.disciple_exp_permyriad, cfg.disciple_daily_ticks),
        ] {
            let Some(character) = characters.get_mut(&char_id) else {
                continue;
            };
            self.grant_transfer_exp(character, permyriad);
            let used_ticks = mentorships.add_used_tick(char_id, day);
            self.persist_mentorship(PersistenceEvent::SaveMentorshipUsage(SaveMentorshipUsage {
                char_id,
                day,
                used_ticks,
            }));
            exhausted |= used_ticks >= daily_ticks;
        }
        exhausted
    }

    /// Bypasses the server exp rates: the share of a level is the balance
    /// value.
    fn grant_transfer_exp(&self, character: &mut Character, permyriad: u32) {
        if permyriad == 0 {
            return;
        }
        let share = |requirement: u32| (requirement as u64 * permyriad as u64 / 10_000).max(1) as u32;
        if character.status.base_level < self.configuration_service.config().game.max_base_level {
            let requirement = self.next_base_level_required_exp(&character.status);
            if requirement != u32::MAX {
                self.add_base_exp(character, share(requirement));
            }
        }
        if character.status.job_level < self.get_job_level_max(character) {
            let requirement = self.next_job_level_required_exp(&character.status);
            if requirement != u32::MAX {
                self.add_job_exp(character, share(requirement));
            }
        }
    }

    fn stop_transfer(&self, characters: &mut Characters, mentorships: &Mentorships, transfer: &Transfer, result: MentorshipResult) {
        let names = mentorships.relations.get(&transfer.disciple_id);
        for (char_id, other, other_name) in [
            (
                transfer.mentor_id,
                transfer.disciple_id,
                names.map(|relation| &relation.disciple_name),
            ),
            (
                transfer.disciple_id,
                transfer.mentor_id,
                names.map(|relation| &relation.mentor_name),
            ),
        ] {
            let other_name = other_name.cloned().unwrap_or_else(|| name_of(characters, other));
            let Some(character) = characters.get_mut(&char_id) else {
                continue;
            };
            if character.move_mode.posture == Posture::Transferring {
                self.end_posture(character);
            }
            self.send_mentorship_result(char_id, result, &other_name);
        }
    }

    fn mentorship_config(&self) -> &'static MentorshipConfig {
        &self.configuration_service.config().game.mentorship
    }

    fn invite_to_mentorship(
        &self,
        characters: &mut Characters,
        mentorships: &mut Mentorships,
        event: CharacterMentorshipRequest,
        tick: u128,
    ) {
        let (inviter, target) = (event.char_id, event.target_id);
        if inviter == target {
            return;
        }
        let cfg = self.mentorship_config();
        let busy = || {
            mentorships.invites.get(&target).is_some_and(|invite| tick <= invite.expires_at)
                || mentorships
                    .last_invite_at
                    .get(&inviter)
                    .is_some_and(|at| tick.saturating_sub(*at) < cfg.invite_cooldown_ms as u128)
        };
        let error = if !within(characters, inviter, target, cfg.invite_range_cells) {
            Some(MentorshipResult::NotNearby)
        } else if busy() {
            Some(MentorshipResult::Busy)
        } else {
            self.mentorship_error(characters, mentorships, event.action, inviter, target, tick)
        };
        let target_name = name_of(characters, target);
        if let Some(error) = error {
            return self.send_mentorship_result(inviter, error, &target_name);
        }
        mentorships.invites.insert(
            target,
            Invite {
                inviter_id: inviter,
                action: event.action,
                expires_at: tick + cfg.invite_timeout_ms as u128,
            },
        );
        mentorships.last_invite_at.insert(inviter, tick);
        self.send_mentorship_invite(target, event.action, inviter, &name_of(characters, inviter));
        self.send_mentorship_result(inviter, MentorshipResult::InviteSent, &target_name);
    }

    fn mentorship_error(
        &self,
        characters: &mut Characters,
        mentorships: &Mentorships,
        action: MentorshipAction,
        inviter: u32,
        target: u32,
        tick: u128,
    ) -> Option<MentorshipResult> {
        let (mentor_id, disciple_id) = roles(action, inviter, target);
        if action == MentorshipAction::Transfer {
            return self.transfer_error(characters, mentorships, mentor_id, disciple_id, tick);
        }
        let level = |id: u32| characters.get(&id).map_or(0, |character| character.status.base_level);
        let cfg = self.mentorship_config();
        mentorships.bond_error(cfg, (mentor_id, level(mentor_id)), (disciple_id, level(disciple_id)))
    }

    fn transfer_error(
        &self,
        characters: &mut Characters,
        mentorships: &Mentorships,
        mentor_id: u32,
        disciple_id: u32,
        tick: u128,
    ) -> Option<MentorshipResult> {
        let cfg = self.mentorship_config();
        if !mentorships.is_mentor_of(mentor_id, disciple_id) {
            return Some(MentorshipResult::NotRelated);
        }
        let (Some(mentor), Some(disciple)) = (characters.get(&mentor_id), characters.get(&disciple_id)) else {
            return Some(MentorshipResult::NotNearby);
        };
        if !levels_match(cfg, mentor.status.base_level, disciple.status.base_level) {
            return Some(MentorshipResult::LevelMismatch);
        }
        if !within(characters, mentor_id, disciple_id, cfg.transfer_range_cells) {
            return Some(MentorshipResult::NotNearby);
        }
        for char_id in [mentor_id, disciple_id] {
            let free = !mentorships.is_transferring(char_id) && characters.get_mut(&char_id).is_some_and(Self::can_start_posture);
            if !free {
                return Some(MentorshipResult::Busy);
            }
        }
        let day = day_of(tick, cfg.day_utc_offset_minutes);
        let exhausted = mentorships.used_ticks(mentor_id, day) >= cfg.mentor_daily_ticks
            || mentorships.used_ticks(disciple_id, day) >= cfg.disciple_daily_ticks;
        exhausted.then_some(MentorshipResult::DailyLimitReached)
    }

    fn start_transfer(&self, characters: &mut Characters, mentorships: &mut Mentorships, mentor_id: u32, disciple_id: u32, tick: u128) {
        for char_id in [mentor_id, disciple_id] {
            if let Some(character) = characters.get_mut(&char_id) {
                self.start_posture(character, Posture::Transferring);
            }
        }
        mentorships.transfers.push(Transfer {
            mentor_id,
            disciple_id,
            next_exp_at: tick + self.mentorship_config().transfer_interval_ms as u128,
        });
        self.send_to_pair(characters, mentor_id, disciple_id, MentorshipResult::TransferStarted);
    }

    fn bond(&self, characters: &Characters, mentorships: &mut Mentorships, mentor_id: u32, disciple_id: u32) {
        mentorships.relations.insert(
            disciple_id,
            Mentorship {
                mentor_id,
                mentor_name: name_of(characters, mentor_id),
                disciple_name: name_of(characters, disciple_id),
            },
        );
        self.persist_mentorship(PersistenceEvent::SaveMentorship(SaveMentorship { disciple_id, mentor_id }));
        for (char_id, other) in [(mentor_id, disciple_id), (disciple_id, mentor_id)] {
            self.send_mentorship_result(char_id, MentorshipResult::Bonded, &name_of(characters, other));
            self.send_mentorship_list(characters, mentorships, char_id);
        }
    }

    fn end_mentorship(&self, characters: &Characters, mentorships: &mut Mentorships, char_id: u32, other: u32) {
        let Some(disciple_id) = mentorships.disciple_of_pair(char_id, other) else {
            return self.send_mentorship_result(char_id, MentorshipResult::NotRelated, &name_of(characters, other));
        };
        let Some(relation) = mentorships.relations.remove(&disciple_id) else {
            return;
        };
        self.persist_mentorship(PersistenceEvent::DeleteMentorship(disciple_id));
        for party in [char_id, other] {
            if !characters.contains_key(&party) {
                continue;
            }
            let other_name = if party == disciple_id {
                &relation.mentor_name
            } else {
                &relation.disciple_name
            };
            self.send_mentorship_result(party, MentorshipResult::Ended, other_name);
            self.send_mentorship_list(characters, mentorships, party);
        }
    }

    fn send_to_pair(&self, characters: &Characters, first: u32, second: u32, result: MentorshipResult) {
        for (char_id, other) in [(first, second), (second, first)] {
            if characters.contains_key(&char_id) {
                self.send_mentorship_result(char_id, result, &name_of(characters, other));
            }
        }
    }

    fn send_mentorship_result(&self, char_id: u32, result: MentorshipResult, name: &str) {
        let mut packet = PacketZcMentorshipResult::new(self.configuration_service.packetver());
        packet.set_result(result as u8);
        let mut other_name = [0 as char; 24];
        name.fill_char_array(other_name.as_mut());
        packet.set_name(other_name);
        packet.fill_raw();
        self.send_mentorship_packet(char_id, packet.raw);
    }

    fn send_mentorship_invite(&self, char_id: u32, action: MentorshipAction, inviter_id: u32, inviter_name: &str) {
        let mut packet = PacketZcMentorshipInvite::new(self.configuration_service.packetver());
        packet.set_action(action.value());
        packet.set_inviter_id(inviter_id);
        let mut name = [0 as char; 24];
        inviter_name.fill_char_array(name.as_mut());
        packet.set_name(name);
        packet.fill_raw();
        self.send_mentorship_packet(char_id, packet.raw);
    }

    fn send_mentorship_list(&self, characters: &Characters, mentorships: &Mentorships, char_id: u32) {
        let packetver = self.configuration_service.packetver();
        let mentor = mentorships
            .relations
            .get(&char_id)
            .map(|relation| (relation.mentor_id, ROLE_MENTOR, relation.mentor_name.as_str()));
        let disciples = mentorships
            .disciples_of(char_id)
            .into_iter()
            .map(|(disciple_id, relation)| (disciple_id, ROLE_DISCIPLE, relation.disciple_name.as_str()));
        let members: Vec<MentorshipMember> = mentor
            .into_iter()
            .chain(disciples)
            .map(|(member_id, role, member_name)| {
                let online = characters.get(&member_id);
                let mut member = MentorshipMember::new(packetver);
                member.set_char_id(member_id);
                member.set_role(role);
                member.set_level(online.map_or(0, |character| u16::try_from(character.status.base_level).unwrap_or(u16::MAX)));
                member.set_online(u8::from(online.is_some()));
                let mut name = [0 as char; 24];
                member_name.fill_char_array(name.as_mut());
                member.set_name(name);
                member.fill_raw();
                member
            })
            .collect();
        let length = PacketZcMentorshipList::base_len(packetver) + MentorshipMember::base_len(packetver) * members.len();
        let mut packet = PacketZcMentorshipList::new(packetver);
        packet.set_members(members);
        packet.set_packet_length(length as i16);
        packet.fill_raw();
        self.send_mentorship_packet(char_id, packet.raw);
    }

    fn send_mentorship_packet(&self, char_id: u32, raw: Vec<u8>) {
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(char_id, raw)))
            .unwrap_or_else(|_| error!("Failed to send mentorship packet to client"));
    }

    fn persist_mentorship(&self, event: PersistenceEvent) {
        self.persistence_event_sender
            .send(event)
            .unwrap_or_else(|_| error!("Failed to queue mentorship persistence"));
    }
}

fn roles(action: MentorshipAction, inviter: u32, target: u32) -> (u32, u32) {
    match action {
        MentorshipAction::AskMentor => (target, inviter),
        _ => (inviter, target),
    }
}

fn name_of(characters: &Characters, char_id: u32) -> String {
    characters.get(&char_id).map(|character| character.name.clone()).unwrap_or_default()
}

fn within(characters: &Characters, from: u32, to: u32, range: u16) -> bool {
    let (Some(from), Some(to)) = (characters.get(&from), characters.get(&to)) else {
        return false;
    };
    to.loaded_from_client_side
        && from.loaded_from_client_side
        && from.map_instance_key == to.map_instance_key
        && cells_between(from, to) <= range
}

fn cells_between(first: &Character, second: &Character) -> u16 {
    first.x.abs_diff(second.x).max(first.y.abs_diff(second.y))
}
