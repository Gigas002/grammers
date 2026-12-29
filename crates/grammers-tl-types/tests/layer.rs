// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_tl_types::LAYER;

#[test]
fn layer_is_238() {
    assert_eq!(LAYER, 238);
}

#[cfg(feature = "tl-api")]
#[test]
fn layer_238_constructors_round_trip() {
    use grammers_tl_types::{Deserializable, Identifiable, Serializable, enums, types};

    let update = enums::Update::ChannelTooLong(types::UpdateChannelTooLong {
        channel_id: 42,
        pts: Some(100),
        last_msg_id: Some(7),
        last_msg_date: Some(1_700_000_000),
        last_message: Some(enums::Message::Empty(types::MessageEmpty {
            id: 7,
            peer_id: None,
        })),
    });
    assert_eq!(types::UpdateChannelTooLong::CONSTRUCTOR_ID, 0x9792_6e24);
    let bytes = update.to_bytes();
    let decoded = enums::Update::from_bytes(&bytes).expect("decode UpdateChannelTooLong");
    assert_eq!(decoded, update);

    let staking = enums::wallet::StakingInfo::from(types::WalletStakingInfo {
        halted: false,
        deposits_closed: false,
        apr: 4.25,
        staked: 1_000,
        available: 500,
        pending_ton: 0,
        round_closes_at: 1_700_000_000,
        daily_profit: Some(10),
        monthly_profit: Some(300),
        earned_total: Some(1_200),
    });
    assert_eq!(types::WalletStakingInfo::CONSTRUCTOR_ID, 0xd90a_0d4a);
    let bytes = staking.to_bytes();
    let decoded = enums::wallet::StakingInfo::from_bytes(&bytes).expect("decode WalletStakingInfo");
    assert_eq!(decoded, staking);
}
