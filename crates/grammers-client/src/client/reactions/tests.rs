use super::*;

#[test]
fn merge_chosen_reactions_preserves_other_own_reactions() {
    let heart = ReactionKind::Emoji("❤️".into());
    let fire = ReactionKind::Emoji("🔥".into());
    let custom = ReactionKind::CustomEmoji(999);

    let after_add = merge_chosen_reactions(std::slice::from_ref(&heart), &fire, true);
    assert_eq!(after_add, vec![heart.clone(), fire.clone()]);

    // Re-adding an existing reaction does not duplicate it.
    let after_dup = merge_chosen_reactions(&after_add, &heart, true);
    assert_eq!(after_dup, vec![fire.clone(), heart.clone()]);

    // Adding custom emoji preserves standard reactions.
    let with_custom = merge_chosen_reactions(&after_dup, &custom, true);
    assert_eq!(
        with_custom,
        vec![fire.clone(), heart.clone(), custom.clone()]
    );

    // Removing just one reaction leaves the remaining two intact.
    let after_remove = merge_chosen_reactions(&with_custom, &heart, false);
    assert_eq!(after_remove, vec![fire, custom]);
}

#[test]
fn reaction_and_chat_reactions_roundtrip() {
    let variants = [
        ReactionKind::Emoji("👍".into()),
        ReactionKind::CustomEmoji(123_456),
        ReactionKind::Paid,
    ];
    for kind in &variants {
        assert_eq!(
            ReactionKind::from_raw(kind.clone().into_raw()),
            Some(kind.clone())
        );
    }
    assert_eq!(ReactionKind::from_raw(tl::enums::Reaction::Empty), None);

    let chat_some = ChatAvailableReactions::Some(variants.to_vec());
    let raw: tl::enums::ChatReactions = chat_some.clone().into();
    assert_eq!(ChatAvailableReactions::from(raw), chat_some);

    let chat_all = ChatAvailableReactions::All { allow_custom: true };
    let raw_all: tl::enums::ChatReactions = chat_all.clone().into();
    assert_eq!(ChatAvailableReactions::from(raw_all), chat_all);

    assert_eq!(
        ChatAvailableReactions::from(tl::enums::ChatReactions::None),
        ChatAvailableReactions::None
    );
}
