use super::*;

#[test]
fn contact_and_new_contact_conversions() {
    let entry = ContactEntry::from(tl::enums::Contact::Contact(tl::types::Contact {
        user_id: 42,
        mutual: true,
    }));
    assert_eq!(
        entry,
        ContactEntry {
            user_id: 42,
            mutual: true,
        }
    );

    let input: tl::enums::InputContact = NewContact {
        client_id: 7,
        phone: "+15550001111".into(),
        first_name: "Alice".into(),
        last_name: "Smith".into(),
    }
    .into();
    let tl::enums::InputContact::InputPhoneContact(c) = input;
    assert_eq!(c.client_id, 7);
    assert_eq!(c.phone, "+15550001111");
    assert_eq!(c.first_name, "Alice");
    assert_eq!(c.last_name, "Smith");
}
